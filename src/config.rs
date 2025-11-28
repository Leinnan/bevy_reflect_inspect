use std::{borrow::Cow, path::Path};

use bevy_app::{App, Update};
use bevy_ecs::{
    prelude::ReflectResource,
    query::Added,
    resource::Resource,
    schedule::{
        common_conditions::{any_match_filter, resource_exists_and_changed},
        IntoScheduleConfigs, SystemCondition,
    },
    system::{Query, Res},
};
use bevy_egui::EguiContext;
use bevy_reflect::Reflect;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, Reflect, Resource)]
#[reflect(Resource)]
pub struct InspectorConfig {
    pub regular_fonts: Vec<Cow<'static, str>>,
}

pub(crate) fn config_plugin(app: &mut App) {
    app.register_type::<InspectorConfig>();
    app.init_resource::<InspectorConfig>();
    app.add_systems(
        Update,
        InspectorConfig::update_contexts.run_if(
            (any_match_filter::<Added<EguiContext>>)
                .or(resource_exists_and_changed::<InspectorConfig>),
        ),
    );
}

impl Default for InspectorConfig {
    fn default() -> Self {
        Self {
            regular_fonts: vec![
                "FiraSans-Regular".into(),
                "SFNSRounded".into(),
                "aptos".into(),
            ],
        }
    }
}

impl InspectorConfig {
    fn dirs() -> Vec<String> {
        let mut dirs = Vec::new();

        #[cfg(target_os = "linux")]
        {
            dirs.push("/usr/share/fonts".into());
        }
        #[cfg(unix)]
        {
            if let Some(home) = std::env::home_dir() {
                #[cfg(target_os = "macos")]
                {
                    dirs.push(format!("{}/Library/Fonts", home.display()));
                }
                #[cfg(target_os = "linux")]
                {
                    dirs.push(format!("{}/.local/share/fonts", home.display()));
                }
            }
        }
        #[cfg(target_os = "windows")]
        {
            if let Ok(dir) = std::env::var("APPDATA") {
                let font_path =
                    std::path::Path::new(&dir).join("../Local/Microsoft/Windows/Fonts/");
                dirs.push(font_path.display().to_string());
            }
        }

        dirs
    }
    pub fn read_font(&self) -> Option<Vec<u8>> {
        for font in self.regular_fonts.iter() {
            for dir in Self::dirs().iter() {
                if let Ok(font) = std::fs::read(Path::new(dir).join(format!("{}.otf", font))) {
                    return Some(font);
                }
                if let Ok(font) = std::fs::read(Path::new(dir).join(format!("{}.ttf", font))) {
                    return Some(font);
                }
            }
        }
        None
    }
    pub fn update_contexts(config: Res<Self>, mut contexts: Query<&mut EguiContext>) {
        if contexts.is_empty() {
            return;
        }
        let Some(font) = config.read_font() else {
            return;
        };
        let font_data = egui::FontData::from_owned(font);
        let mut fonts = egui::FontDefinitions::default();
        fonts
            .font_data
            .insert("regular".to_owned(), font_data.into());

        // Put my font first (highest priority) for proportional text:
        fonts
            .families
            .entry(egui::FontFamily::Proportional)
            .or_default()
            .insert(0, "regular".to_owned());

        // Put my font as last fallback for monospace:
        fonts
            .families
            .entry(egui::FontFamily::Monospace)
            .or_default()
            .push("regular".to_owned());
        for mut context in contexts.iter_mut() {
            context.get_mut().set_fonts(fonts.clone());
        }
    }
}
