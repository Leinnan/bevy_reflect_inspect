use bevy_app::Plugin;
use bevy_ecs::{
    component::ComponentId,
    query::With,
    reflect::AppTypeRegistry,
    resource::Resource,
    schedule::{BoxedCondition, IntoScheduleConfigs, SystemCondition},
    system::{IntoSystem, Query, Res, ResMut},
    world::World,
};
use bevy_egui::{EguiContext, EguiPrimaryContextPass, PrimaryEguiContext};
use bevy_reflect::{Reflect, ReflectFromPtr};
use egui::{Id, Layout};
use serde::{Deserialize, Serialize};
use std::{borrow::Cow, marker::PhantomData, sync::Mutex};

pub struct ResInspectorPlugin<T> {
    condition: Mutex<Option<BoxedCondition>>,
    marker: PhantomData<fn() -> T>,
}

impl<T> Default for ResInspectorPlugin<T> {
    fn default() -> Self {
        Self {
            marker: PhantomData,
            condition: Mutex::new(None),
        }
    }
}

impl<T> ResInspectorPlugin<T> {
    pub fn new() -> Self {
        Self::default()
    }

    /// Only show the UI of the specified condition is active
    pub fn run_if<M>(mut self, condition: impl SystemCondition<M>) -> Self {
        let condition_system = IntoSystem::into_system(condition);
        self.condition = Mutex::new(Some(Box::new(condition_system) as BoxedCondition));
        self
    }
}

impl<T: Resource + Reflect> Plugin for ResInspectorPlugin<T> {
    fn build(&self, app: &mut bevy_app::App) {
        let condition = self.condition.lock().unwrap().take();
        let mut system = res_ui::<T>.into_configs();
        if let Some(condition) = condition {
            system.run_if_dyn(condition);
        }
        app.add_systems(EguiPrimaryContextPass, system);
    }
}

fn res_ui<T: Resource + Reflect>(
    registry: Res<AppTypeRegistry>,
    mut q: Query<&mut EguiContext, With<PrimaryEguiContext>>,
    mut res: ResMut<T>,
) {
    let Ok(mut egui_context) = q.single_mut() else {
        return;
    };
    let type_registry = registry.read();
    egui::Window::new(format!("{:?}", disqualified::ShortName::of::<T>()))
        .id(Id::new(core::any::TypeId::of::<T>()).with("window"))
        .default_size((0., 0.))
        .hscroll(true)
        .vscroll(true)
        .show(egui_context.get_mut(), |ui| {
            ui.with_layout(
                Layout::top_down(egui::Align::Min).with_cross_justify(true),
                |ui| {
                    crate::show(
                        &type_registry,
                        ui,
                        Id::new(core::any::TypeId::of::<T>()),
                        res.as_partial_reflect_mut(),
                        None,
                    );
                    ui.add_space(10.0);
                },
            )
        });
}
#[derive(Debug, Clone, Deserialize, Serialize)]
struct ActiveInspectorData {
    pub component_id: usize,
    pub name: std::borrow::Cow<'static, str>,
}

pub fn resources_window(world: &mut World) {
    let egui_context = world
        .query_filtered::<&mut EguiContext, With<PrimaryEguiContext>>()
        .single(world);

    let Ok(egui_context) = egui_context else {
        return;
    };
    let mut egui_context = egui_context.clone();
    let type_registry = world.resource::<AppTypeRegistry>().0.clone();
    let type_registry = type_registry.read();

    egui::Window::new("Resources")
        .min_height(150.0)
        .min_width(200.0)
        .hscroll(true)
        .vscroll(true)
        .show(egui_context.get_mut(), |ui| {
            let active_resource_data =
                ui.data(|r| r.get_temp::<ActiveInspectorData>("active_resource".into()));
            let active_resource_index = active_resource_data
                .as_ref()
                .map(|r| r.component_id)
                .unwrap_or(0);
            let text = active_resource_data
                .as_ref()
                .map(|r| r.name.clone())
                .unwrap_or("None".into());
            egui::ComboBox::new("active_res", "Select Resource")
                .selected_text(text)
                .show_ui(ui, |ui| {
                    let resources: Vec<(ComponentId, String)> = world
                        .iter_resources()
                        .flat_map(|r| {
                            let type_id = r.0.type_id()?;
                            type_registry.get_type_data::<ReflectFromPtr>(type_id)?;
                            Some((r.0.id(), r.0.name().to_string()))
                        })
                        .collect();
                    for (id, name) in &resources {
                        if ui
                            .selectable_label(id.index().eq(&active_resource_index), name)
                            .clicked()
                        {
                            ui.data_mut(|r| {
                                r.insert_temp::<ActiveInspectorData>(
                                    "active_resource".into(),
                                    ActiveInspectorData {
                                        component_id: id.index(),
                                        name: Cow::Owned(name.clone()),
                                    },
                                )
                            })
                        };
                    }
                });

            let Some(active_resource) = active_resource_data else {
                return;
            };
            let Some(res) =
                world.get_resource_mut_by_id(ComponentId::new(active_resource.component_id))
            else {
                return;
            };
            let Some(type_info) = type_registry.get_with_type_path(&active_resource.name) else {
                return;
            };

            let Some(reflect_from_ptr) = type_info.data::<ReflectFromPtr>() else {
                return;
            };
            let mut value = res.map_unchanged(|ptr| {
                // SAFETY: ptr is of type type_id as required in safety contract, type_id was checked above
                unsafe { reflect_from_ptr.as_reflect_mut(ptr) }
            });
            ui.add_space(10.0);
            crate::show(
                &type_registry,
                ui,
                Id::new("ActiveResUi"),
                value.as_partial_reflect_mut(),
                None,
            );
        });
}
