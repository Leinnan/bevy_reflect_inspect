use std::ops::Sub;

use bevy_color::LinearRgba;
use bevy_ecs::{entity::Entity, name::Name};
use bevy_math::Vec3;
use bevy_reflect::{PartialReflect, attributes::CustomAttributes};
use egui::{DragValue, Layout, RichText};

use crate::{Inspector, button_group::UiBuilderExt, show};

impl Inspector for bevy_platform::time::Instant {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        options: Option<&CustomAttributes>,
        id: egui::Id,
        registry: &bevy_reflect::TypeRegistry,
    ) -> bool {
        show(
            registry,
            ui,
            id,
            self.elapsed().as_partial_reflect_mut(),
            options,
        )
    }
}

impl Inspector for LinearRgba {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        _: Option<&CustomAttributes>,
        _: egui::Id,
        _: &bevy_reflect::TypeRegistry,
    ) -> bool {
        let mut color = [self.red, self.green, self.blue, self.alpha];
        // let initial_size = egui::vec2(
        //     ui.available_size_before_wrap().x,
        //     ui.spacing().interact_size.y, // Assume there will be something interactive on the horizontal layout
        // );
        let spacing = ui.spacing().interact_size;
        ui.spacing_mut().interact_size.x =
            ui.available_size_before_wrap().x.sub(10.0).max(spacing.x);
        if ui
            .with_layout(Layout::top_down_justified(egui::Align::Center), |ui| {
                ui.color_edit_button_rgba_premultiplied(&mut color)
            })
            .inner
            .changed()
        {
            self.red = color[0];
            self.green = color[1];
            self.blue = color[2];
            self.alpha = color[3];
            return true;
        }
        ui.spacing_mut().interact_size.x = spacing.x;
        false
    }
}

impl Inspector for Entity {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        _: Option<&CustomAttributes>,
        _id: egui::Id,
        _: &bevy_reflect::TypeRegistry,
    ) -> bool {
        ui.label(format!("{}", self));
        false
    }
}

impl Inspector for Name {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        _: Option<&CustomAttributes>,
        id: egui::Id,
        _: &bevy_reflect::TypeRegistry,
    ) -> bool {
        let mut changed = false;
        self.mutate(|str| {
            changed = ui.text_edit_singleline(str).labelled_by(id).changed();
        });
        changed
    }
}

impl Inspector for Vec3 {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        _: Option<&CustomAttributes>,
        id: egui::Id,
        _: &bevy_reflect::TypeRegistry,
    ) -> bool {
        let mut changed = false;
        let width = (ui.available_width() / 3.0 - 20.0).max(10.0);
        ui.with_layout(
            Layout::left_to_right(egui::Align::Min).with_cross_justify(true),
            |ui| {
                egui::Grid::new(id.with("SS"))
                    .num_columns(3)
                    .show(ui, |ui| {
                        ui.btn_frame().show(ui, |ui| {
                            ui.add_sized(
                                [20.0, 20.0],
                                egui::Label::new(RichText::new("X")).selectable(false),
                            );
                            changed |= ui
                                .add_sized(
                                    [width.sub(20.0).max(30.0), 20.0],
                                    DragValue::new(&mut self.x).speed(0.01).min_decimals(1),
                                )
                                .changed();
                        });
                        ui.btn_frame().show(ui, |ui| {
                            ui.add_sized(
                                [20.0, 20.0],
                                egui::Label::new(RichText::new("Y")).selectable(false),
                            );
                            changed |= ui
                                .add_sized(
                                    [width.sub(20.0).max(30.0), 20.0],
                                    DragValue::new(&mut self.y).speed(0.01).min_decimals(1),
                                )
                                .changed();
                        });
                        ui.btn_frame().show(ui, |ui| {
                            ui.add_sized(
                                [20.0, 20.0],
                                egui::Label::new(RichText::new("Z")).selectable(false),
                            );
                            changed |= ui
                                .add_sized(
                                    [width.sub(20.0).max(30.0), 20.0],
                                    DragValue::new(&mut self.z).speed(0.01).min_decimals(1),
                                )
                                .changed();
                        });
                    });
            },
        );
        changed
    }
}

impl Inspector for bevy_math::Vec2 {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        _: Option<&CustomAttributes>,
        id: egui::Id,
        _: &bevy_reflect::TypeRegistry,
    ) -> bool {
        let mut changed = false;
        let width = (ui.available_width() / 2.0 - 20.0).max(10.0);

        ui.with_layout(
            Layout::left_to_right(egui::Align::Center).with_cross_justify(true),
            |ui| {
                egui::Grid::new(id.with("SS"))
                    .num_columns(2)
                    .show(ui, |ui| {
                        ui.btn_frame().show(ui, |ui| {
                            ui.add_sized(
                                [20.0, 20.0],
                                egui::Label::new(RichText::new("X")).selectable(false),
                            );
                            changed |= ui
                                .add_sized(
                                    [width.sub(20.0).max(30.0), 20.0],
                                    DragValue::new(&mut self.x).speed(0.01).min_decimals(1),
                                )
                                .changed();
                        });
                        ui.btn_frame().show(ui, |ui| {
                            ui.add_sized(
                                [20.0, 20.0],
                                egui::Label::new(RichText::new("Y")).selectable(false),
                            );
                            changed |= ui
                                .add_sized(
                                    [width.sub(20.0).max(30.0), 20.0],
                                    DragValue::new(&mut self.y).speed(0.01).min_decimals(1),
                                )
                                .changed();
                        });
                    });
            },
        );
        changed
    }
}
