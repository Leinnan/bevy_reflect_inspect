use bevy_asset::{AssetServer, Assets, Handle};
use bevy_ecs::{
    query::With,
    system::{In, Query, Res, ResMut},
};
use bevy_egui::{EguiContext, EguiTextureHandle, PrimaryEguiContext};
use bevy_image::{Image, TextureAtlasLayout};
use bevy_math::URect;
use bevy_platform::collections::HashMap;
use egui::{Context, TextureId, Vec2, load::SizedTexture};
use serde::{Deserialize, Serialize};

use crate::image_texture_conversion;

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct TextureData(pub TextureId, pub Vec2);

impl From<TextureData> for SizedTexture {
    fn from(texture_data: TextureData) -> Self {
        SizedTexture {
            id: texture_data.0,
            size: texture_data.1,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ImagesData(pub HashMap<String, TextureData>);

/// Gets or loads a scaled down texture for the given image.
pub fn get_or_load_trimmed(
    ctx: &Context,
    image: &Handle<Image>,
    rect: Option<URect>,
) -> Option<TextureData> {
    let textures_data = ctx.data(|s| s.get_temp::<ImagesData>("images_data".into()))?;

    let key = match image.path() {
        Some(p) => format!("{:?}:{:?}", p, rect),
        None => format!("{:?}:{:?}", image.id().untyped(), rect),
    };
    textures_data.0.get(&key).cloned()
    // let new_texture_info = {
    //     let (mut egui_user_textures, mut images) =
    //         match world.get_two_resources_mut::<bevy_egui::EguiUserTextures, Assets<Image>>() {
    //             (Ok(a), Ok(b)) => (a, b),
    //             _ => return None,
    //         };
    //     let original = images.get(image)?;

    //     let (image_gen, is_srgb) = image_texture_conversion::try_into_dynamic(original)?;
    //     let resized = image_gen.crop_imm(rect.min.x, rect.min.y, rect.width(), rect.height());
    //     let resized = image_texture_conversion::from_dynamic(resized, is_srgb);

    //     let size = Vec2::new(resized.width() as f32, resized.height() as f32);
    //     let resized_handle = images.add(resized);
    //     let texture_id = egui_user_textures.add_image(resized_handle.clone());
    //     RescaledTextureInfo {
    //         base_image: image.clone(),
    //         scaled_image: resized_handle.clone(),
    //         info: SizedTexture {
    //             id: texture_id,
    //             size,
    //         },
    //     }
    // };
    // if let Ok(mut resource) = world.get_resource_mut::<Self>() {
    //     resource
    //         .trimmed_textures
    //         .insert(key, new_texture_info.clone());
    // }
    // Some(new_texture_info)
}

pub fn load_textures(
    In((img, layout)): In<(Handle<Image>, TextureAtlasLayout)>,
    mut q: Query<&mut EguiContext, With<PrimaryEguiContext>>,
    mut images: ResMut<Assets<Image>>,
    asset_server: Res<AssetServer>,
    mut egui_txt: ResMut<bevy_egui::EguiUserTextures>,
) {
    let Ok(mut egui_context) = q.single_mut() else {
        return;
    };
    bevy_log::warn!("LOADING TEXTURE");
    let mut textures_data = egui_context
        .get_mut()
        .data_mut(|s| s.get_temp::<ImagesData>("images_data".into()))
        .unwrap_or_default();

    let path = asset_server
        .get_path(img.id().untyped())
        .map(|s| s.path().to_string_lossy().to_string())
        .unwrap_or(format!("{:?}", img.id().untyped()));
    let Some(image) = images.get(img.id()) else {
        return;
    };
    if image
        .texture_descriptor
        .dimension
        .ne(&bevy_render::render_resource::TextureDimension::D2)
    {
        return;
    }
    let Some((image_gen, is_srgb)) = image_texture_conversion::try_into_dynamic(image) else {
        return;
    };
    for rect in layout.textures.iter() {
        let key = format!("{path}:{:?}", Some(rect));
        let resized = image_gen.crop_imm(rect.min.x, rect.min.y, rect.width(), rect.height());
        let resized = image_texture_conversion::from_dynamic(resized, is_srgb);
        let resized_handle = images.add(resized);
        let texture_id = egui_txt.add_image(EguiTextureHandle::Strong(resized_handle.clone()));

        bevy_log::warn!("ADDED {key}");
        textures_data.0.insert(
            key,
            TextureData(
                texture_id,
                Vec2::new(rect.width() as f32, rect.height() as f32),
            ),
        );
    }

    egui_context
        .get_mut()
        .data_mut(|s| s.insert_temp::<ImagesData>("images_data".into(), textures_data.clone()));
}

pub fn load_texture(
    In((img, rect, id)): In<(Handle<Image>, Option<URect>, Option<String>)>,
    mut q: Query<&mut EguiContext, With<PrimaryEguiContext>>,
    mut images: ResMut<Assets<Image>>,
    asset_server: Res<AssetServer>,
    mut egui_txt: ResMut<bevy_egui::EguiUserTextures>,
) {
    let Ok(mut egui_context) = q.single_mut() else {
        bevy_log::warn!("NO CONTEXT");
        return;
    };
    let mut textures_data = egui_context
        .get_mut()
        .data_mut(|s| s.get_temp::<ImagesData>("images_data".into()))
        .unwrap_or_default();

    let key = match id {
        Some(key) => key,
        None => asset_server
            .get_path(img.id().untyped())
            .map(|s| s.path().to_string_lossy().to_string())
            .unwrap_or(format!("{:?}", img.id().untyped())),
    };

    if textures_data.0.contains_key(&key) {
        bevy_log::warn!("NO TEXTURE DATA");
        return;
    }
    let Some(image) = images.get(img.id()) else {
        bevy_log::warn!("NO IMAGE");
        return;
    };
    if image
        .texture_descriptor
        .dimension
        .ne(&bevy_render::render_resource::TextureDimension::D2)
    {
        bevy_log::warn!("WRONG DIMENSIONS");
        return;
    }
    let Some(rect) = rect else {
        let size = Vec2::new(image.width() as f32, image.height() as f32);
        let texture_id = egui_txt.add_image(EguiTextureHandle::Strong(img.clone()));
        // let new_info = RescaledTextureInfo {
        //     base_image: img.clone(),
        //     scaled_image: img.clone(),
        //     info: SizedTexture {
        //         id: texture_id,
        //         size: [image.size().x as f32, image.size().y as f32].into(),
        //     },
        // };
        textures_data.0.insert(key, TextureData(texture_id, size));
        egui_context
            .get_mut()
            .data_mut(|s| s.insert_temp::<ImagesData>("images_data".into(), textures_data.clone()));
        return;
    };
    let Some((image_gen, is_srgb)) = image_texture_conversion::try_into_dynamic(image) else {
        bevy_log::warn!(
            "CANNOT CONVERT IMAGE: {:?}",
            image.texture_descriptor.format
        );
        return;
    };

    let resized = image_gen.crop_imm(rect.min.x, rect.min.y, rect.width(), rect.height());
    let resized = image_texture_conversion::from_dynamic(resized, is_srgb);

    // let size = Vec2::new(resized.width() as f32, resized.height() as f32);
    let resized_handle = images.add(resized);
    let texture_id = egui_txt.add_image(EguiTextureHandle::Strong(resized_handle.clone()));

    textures_data.0.insert(
        key,
        TextureData(
            texture_id,
            Vec2::new(rect.width() as f32, rect.height() as f32),
        ),
    );
    egui_context
        .get_mut()
        .data_mut(|s| s.insert_temp::<ImagesData>("images_data".into(), textures_data.clone()));
}
