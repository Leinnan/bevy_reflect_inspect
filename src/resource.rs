use bevy_app::Plugin;
use bevy_ecs::{
    component::ComponentId,
    query::With,
    reflect::AppTypeRegistry,
    resource::Resource,
    schedule::{BoxedCondition, Condition, IntoScheduleConfigs},
    system::{IntoSystem, Query, Res, ResMut},
    world::World,
};
use bevy_egui::{EguiContext, EguiPrimaryContextPass, PrimaryEguiContext};
use bevy_reflect::{Reflect, ReflectFromPtr};
use egui::{Id, Layout};
use std::{marker::PhantomData, sync::Mutex};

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
    pub fn run_if<M>(mut self, condition: impl Condition<M>) -> Self {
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
    let resources: Vec<(ComponentId, String, core::any::TypeId)> = world
        .iter_resources()
        .map(|r| (r.0.id(), r.0.name().to_string(), r.0.type_id().unwrap()))
        .collect();
    egui::Window::new("RESOURCES")
        .default_size((0., 0.))
        .hscroll(true)
        .vscroll(true)
        .show(egui_context.get_mut(), |ui| {
            // ui.with_layout(
            //     Layout::top_down(egui::Align::Min).with_cross_justify(true),
            //     |ui| {
            for (id, name, type_id) in &resources {
                let Some(res) = world.get_resource_mut_by_id(*id) else {
                    continue;
                };
                let Some(reflect_from_ptr) =
                    type_registry.get_type_data::<ReflectFromPtr>(*type_id)
                else {
                    continue;
                };
                let mut value = res.map_unchanged(|ptr| {
                    // SAFETY: ptr is of type type_id as required in safety contract, type_id was checked above
                    unsafe { reflect_from_ptr.as_reflect_mut(ptr) }
                });
                ui.collapsing(name.as_str(), |ui| {
                    crate::show(
                        &type_registry,
                        ui,
                        Id::new(name.as_str()),
                        value.as_partial_reflect_mut(),
                        None,
                    );
                });
            }
            ui.add_space(10.0);
            //     },
            // )
        });
}
