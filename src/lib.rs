use std::{
    any::{Any, TypeId},
    borrow::Cow,
    hash,
    num::{NonZeroU16, NonZeroU32, NonZeroU64},
};

use bevy_app::App;
use bevy_color::LinearRgba;
use bevy_ecs::{entity::Entity, name::Name};
use bevy_math::{Vec2, Vec3};
use bevy_reflect::{
    Array, DynamicEnum, DynamicStruct, DynamicTuple, DynamicVariant, Enum, FromType, List,
    PartialReflect, Reflect, ReflectMut, Struct, Tuple, TupleStruct, TypeInfo, TypeRegistry,
    VariantInfo, attributes::CustomAttributes, prelude::ReflectDefault,
};
use egui::{Align, Color32, Id, Layout, Margin, Response, RichText, Ui, WidgetText};
use serde::{Deserialize, Serialize};

use crate::{
    button_group::{ButtonGroupElement, UiBuilderExt},
    std_impl::{all_unit_variants, is_option_type},
};

pub mod attribute_provider;
pub mod bevy_impl;
pub mod button_group;
pub mod config;
pub mod hierarchy;
pub mod image_texture_conversion;
pub mod images;
pub mod resource;
pub mod std_impl;

pub use bevy_egui;
pub use egui;

pub trait TooltipHelper {
    fn add_tooltip(self, text: Option<&str>, on_disabled_too: bool) -> Self;
}

impl TooltipHelper for Response {
    fn add_tooltip(mut self, text: Option<&str>, on_disabled_too: bool) -> Self {
        if let Some(text) = text {
            if !text.is_empty() {
                self = self.on_hover_text(text);
                if on_disabled_too {
                    self = self.on_disabled_hover_text(text);
                }
            }
        }
        self
    }
}

pub trait Inspector: Reflect {
    fn ui(
        &mut self,
        ui: &mut egui::Ui,
        options: Option<&CustomAttributes>,
        id: egui::Id,
        registry: &TypeRegistry,
    ) -> bool;
}

#[derive(Serialize, Deserialize, Clone)]
pub struct UndoerStorage<T: Default + Clone + PartialEq> {
    pub undoer: egui::util::undoer::Undoer<T>,
    counter: f64,
    key: Id,
}

impl<T: Default + Clone + PartialEq + 'static> Default for UndoerStorage<T> {
    fn default() -> Self {
        Self {
            undoer: egui::util::undoer::Undoer::default(),
            counter: 0.0,
            key: Id::new(""),
        }
    }
}

impl<T: Default + Clone + PartialEq + Send + Sync + 'static + Reflect> UndoerStorage<T> {
    pub fn get_undoer(value: &T, ui: &Ui, id: impl hash::Hash) -> Self {
        let this_id = Id::new(value.reflect_type_path()).with(id);
        ui.data_mut(|d| {
            let data = d.get_temp_mut_or_default::<UndoerStorage<T>>(this_id);
            data.key = this_id;
            data.counter += 0.1;
            data.undoer.feed_state(data.counter, value);
            data.clone()
        })
    }
    pub fn try_undo(&mut self, ui: &mut Ui, value: &T) -> Option<T> {
        if let Some(new_state) = self.undoer.undo(value) {
            let new_state = new_state.to_owned();
            self.save(ui);
            Some(new_state)
        } else {
            None
        }
    }
    pub fn try_redo(&mut self, ui: &mut Ui, value: &T) -> Option<T> {
        if let Some(new_state) = self.undoer.redo(value) {
            let new_state = new_state.to_owned();
            self.save(ui);
            Some(new_state)
        } else {
            None
        }
    }
    pub fn save(&self, ui: &mut Ui) {
        ui.data_mut(|d| d.insert_temp(self.key, self.clone()));
    }

    pub fn draw_ui(&mut self, ui: &mut Ui, value: &mut T) -> bool {
        if ui
            .add_enabled(self.undoer.has_undo(value), egui::Button::new("Undo"))
            .clicked()
        {
            match self.try_undo(ui, value) {
                Some(new_state) => {
                    *value = new_state;
                    true
                }
                None => false,
            }
        } else if ui
            .add_enabled(self.undoer.has_redo(value), egui::Button::new("Redo"))
            .clicked()
        {
            match self.try_redo(ui, value) {
                Some(new_state) => {
                    *value = new_state;
                    true
                }
                None => false,
            }
        } else {
            false
        }
    }
}
pub fn plugin(app: &mut App) {
    app.add_plugins(config::config_plugin);
    app.register_type_data::<f32, InspectorImpl>();
    app.register_type_data::<f64, InspectorImpl>();
    app.register_type_data::<i8, InspectorImpl>();
    app.register_type_data::<i16, InspectorImpl>();
    app.register_type_data::<i32, InspectorImpl>();
    app.register_type_data::<i64, InspectorImpl>();
    app.register_type_data::<u8, InspectorImpl>();
    app.register_type_data::<u16, InspectorImpl>();
    app.register_type_data::<u32, InspectorImpl>();
    app.register_type_data::<u64, InspectorImpl>();
    app.register_type_data::<isize, InspectorImpl>();
    app.register_type_data::<usize, InspectorImpl>();
    app.register_type_data::<NonZeroU16, InspectorImpl>();
    app.register_type_data::<NonZeroU32, InspectorImpl>();
    app.register_type_data::<NonZeroU64, InspectorImpl>();
    app.register_type_data::<String, InspectorImpl>();
    app.register_type_data::<Cow<str>, InspectorImpl>();
    app.register_type_data::<bool, InspectorImpl>();
    app.register_type_data::<core::time::Duration, InspectorImpl>();
    app.register_type_data::<bevy_platform::time::Instant, InspectorImpl>();
    app.register_type_data::<LinearRgba, InspectorImpl>();
    app.register_type_data::<Name, InspectorImpl>();
    app.register_type_data::<Entity, InspectorImpl>();
    app.register_type_data::<Vec2, InspectorImpl>();
    app.register_type_data::<Vec3, InspectorImpl>();
}

type InspectorImplFn =
    fn(&mut dyn Any, &mut egui::Ui, Option<&CustomAttributes>, egui::Id, &TypeRegistry) -> bool;

#[derive(Clone)]
pub struct InspectorImpl {
    pub fn_mut: InspectorImplFn,
}
fn ui_vtable<T: Inspector>(
    val: &mut dyn Any,
    ui: &mut egui::Ui,
    options: Option<&CustomAttributes>,
    id: egui::Id,
    env: &TypeRegistry,
) -> bool {
    let val = val.downcast_mut::<T>().unwrap();
    T::ui(val, ui, options, id, env)
}

impl<T: Inspector> FromType<T> for InspectorImpl {
    fn from_type() -> Self {
        InspectorImpl {
            fn_mut: ui_vtable::<T>,
        }
    }
}

pub fn show(
    type_reg: &TypeRegistry,
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut dyn PartialReflect,
    options: Option<&CustomAttributes>,
) -> bool {
    // ui.style_mut().debug.show_expand_width = true;
    // ui.style_mut().debug.show_expand_height = true;

    // ui.style_mut().debug.debug_on_hover = true;
    // ui.style_mut().spacing.window_margin = Margin::symmetric(4, 4);
    if let Some(data) = value
        .try_as_reflect_mut()
        .and_then(|r| type_reg.get_type_data::<InspectorImpl>(r.reflect_type_info().type_id()))
    {
        if let Some(value) = value.try_as_reflect_mut() {
            return (data.fn_mut)(value.as_any_mut(), ui, options, id, type_reg);
        }
    }
    match value.reflect_mut() {
        ReflectMut::Struct(value) => show_struct(type_reg, ui, id, value),
        ReflectMut::TupleStruct(tuple_struct) => show_tuple_struct(type_reg, ui, id, tuple_struct),
        ReflectMut::Tuple(tuple) => show_tuple(type_reg, ui, id, tuple),
        ReflectMut::List(list) => show_list(type_reg, ui, id, list),
        ReflectMut::Array(array) => show_array(type_reg, ui, id, array),
        // ReflectMut::Map(map) => todo!(),
        // ReflectMut::Set(set) => todo!(),
        ReflectMut::Enum(enum_value) => show_enum(type_reg, ui, id, enum_value),
        ReflectMut::Opaque(partial_reflect) => {
            ui.heading(partial_reflect.reflect_type_path());
            false
        }
        _ => {
            ui.add(
                egui::Label::new(WidgetText::Text(value.reflect_type_path().to_string()).code())
                    .selectable(false),
            );
            false
        }
    }
}

fn show_tuple(
    type_reg: &TypeRegistry,
    ui: &mut egui::Ui,
    id: egui::Id,
    tuple: &mut dyn Tuple,
) -> bool {
    let Some(bevy_reflect::TypeInfo::Tuple(type_info)) = tuple.get_represented_type_info() else {
        return false;
    };
    let mut changed = false;

    if type_info.field_len() < 2 {
        let Some(field) = tuple.field_mut(0) else {
            return false;
        };
        let Some(field_info) = type_info.field_at(0) else {
            return false;
        };
        return show(
            type_reg,
            ui,
            id,
            field,
            Some(field_info.custom_attributes()),
        );
    }
    let struct_margin = inline_tweak::tweak!(14i8);
    egui::Grid::new(id.with("grid"))
        .striped(true)
        .num_columns(2)
        .show(ui, |ui| {
            for i in 0..tuple.field_len() {
                let Some(field_info) = type_info.field_at(i) else {
                    continue;
                };
                let Some(field) = tuple.field_mut(i) else {
                    continue;
                };

                let id = ui
                    .push_id(id.with(i), |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(i.to_string()).strong())
                                .selectable(false),
                        )
                        .add_tooltip(field_info.docs(), true)
                    })
                    .inner
                    .id;
                egui::Frame::new()
                    .outer_margin(Margin::symmetric(struct_margin, 0))
                    .show(ui, |ui| {
                        ui.with_layout(
                            Layout::top_down(Align::Min).with_cross_justify(true),
                            |ui| {
                                changed |= show(
                                    type_reg,
                                    ui,
                                    id.with("id").with(i),
                                    field,
                                    Some(field_info.custom_attributes()),
                                );
                            },
                        );
                    });
                ui.end_row();
            }
        });
    changed
}

fn show_array(
    type_reg: &TypeRegistry,
    ui: &mut egui::Ui,
    id: egui::Id,
    array: &mut dyn Array,
) -> bool {
    let Some(bevy_reflect::TypeInfo::Array(_)) = array.get_represented_type_info() else {
        return false;
    };
    let mut changed = false;
    egui::Grid::new(id.with("grid"))
        .striped(true)
        .num_columns(2)
        .spacing([0.0, 10.0])
        .show(ui, |ui| {
            for i in 0..array.len() {
                egui::Frame::new()
                    .inner_margin(Margin {
                        left: 10,
                        right: 10,
                        top: 0,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(format!("[{i}]"))).selectable(false),
                            );
                        });
                    });
                if let Some(value) = array.get_mut(i) {
                    ui.with_layout(
                        Layout::top_down(Align::Min).with_cross_justify(true),
                        |ui| {
                            changed |= show(type_reg, ui, id.with(i), value, None);
                        },
                    );
                };
                ui.end_row();
            }
        });
    changed
}
pub fn snake_to_title(s: &str) -> String {
    s.split('_')
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn show_tuple_struct(
    type_reg: &TypeRegistry,
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut dyn TupleStruct,
) -> bool {
    let Some(bevy_reflect::TypeInfo::TupleStruct(type_info)) = value.get_represented_type_info()
    else {
        return false;
    };
    let mut changed = false;

    if type_info.field_len() < 2 {
        let Some(field) = value.field_mut(0) else {
            return false;
        };
        let Some(field_info) = type_info.field_at(0) else {
            return false;
        };
        return show(
            type_reg,
            ui,
            id,
            field,
            Some(field_info.custom_attributes()),
        );
    }
    let struct_margin = inline_tweak::tweak!(14i8);
    egui::Grid::new(id.with("grid"))
        .striped(true)
        .num_columns(2)
        .show(ui, |ui| {
            for i in 0..value.field_len() {
                let Some(field_info) = type_info.field_at(i) else {
                    continue;
                };
                let Some(field) = value.field_mut(i) else {
                    continue;
                };

                let id = ui
                    .push_id(id.with(i), |ui| {
                        ui.add(
                            egui::Label::new(RichText::new(i.to_string()).strong())
                                .selectable(false),
                        )
                        .add_tooltip(field_info.docs(), true)
                    })
                    .inner
                    .id;
                egui::Frame::new()
                    .outer_margin(Margin::symmetric(struct_margin, 0))
                    .show(ui, |ui| {
                        ui.with_layout(
                            Layout::top_down(Align::Min).with_cross_justify(true),
                            |ui| {
                                changed |= show(
                                    type_reg,
                                    ui,
                                    id.with("id").with(i),
                                    field,
                                    Some(field_info.custom_attributes()),
                                );
                            },
                        );
                    });
                ui.end_row();
            }
        });
    changed
}
pub fn show_struct(
    type_reg: &TypeRegistry,
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut dyn Struct,
) -> bool {
    // let struct_margin = inline_tweak::tweak!(0i8);
    let Some(bevy_reflect::TypeInfo::Struct(type_info)) = value.get_represented_type_info() else {
        return false;
    };
    let mut changed = false;
    egui::Grid::new(id.with("grid"))
        .striped(true)
        .num_columns(2)
        .spacing([0.0, 10.0])
        .show(ui, |ui| {
            for i in 0..value.field_len() {
                let Some(field_info) = type_info.field_at(i) else {
                    continue;
                };

                let Some(field) = value.field_at_mut(i) else {
                    continue;
                };

                egui::Frame::new()
                    .inner_margin(Margin {
                        left: 10,
                        right: 10,
                        top: 0,
                        bottom: 0,
                    })
                    .show(ui, |ui| {
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(snake_to_title(field_info.name())))
                                    .selectable(false),
                            )
                            .add_tooltip(field_info.docs(), true);
                        });
                    });
                ui.with_layout(Layout::top_down(Align::Min).with_main_justify(true), |ui| {
                    changed |= show(
                        type_reg,
                        ui,
                        id.with(field_info.name()),
                        field,
                        Some(field_info.custom_attributes()),
                    );
                });
                ui.end_row();
            }
        });

    changed
}

enum ListOp {
    AddElement(usize),
    RemoveElement(usize),
    MoveElementUp(usize),
    MoveElementDown(usize),
    MoveFromTo(usize, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ListDrag {
    index: usize,
    id: egui::Id,
}

pub fn show_list(
    type_reg: &TypeRegistry,
    ui: &mut egui::Ui,
    id: egui::Id,
    list: &mut dyn List,
) -> bool {
    let mut changed = false;
    egui::Frame::default()
        .stroke(ui.visuals().widgets.noninteractive.bg_stroke)
        .fill(ui.visuals().extreme_bg_color)
        // .shadow(Shadow:)
        .corner_radius(5)
        .inner_margin(8i8)
        .show(ui, |ui| {
            ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                let mut op = None;
                let len = list.len();
                ui.with_layout(Layout::left_to_right(egui::Align::Min), |ui| {
                    ui.add(
                        egui::Label::new(RichText::new(format!("{} elements", len)))
                            .extend()
                            .selectable(false),
                    );

                    ui.add_space(10.0);
                    let available_space = ui.available_size();

                    ui.allocate_ui_with_layout(
                        available_space,
                        Layout::right_to_left(egui::Align::Min),
                        |ui| {
                            if ui
                                .add(egui::Button::new("+"))
                                .on_hover_text("Add new element")
                                .clicked()
                            {
                                op = Some(ListOp::AddElement(0));
                            }
                        },
                    );
                });
                ui.separator();

                let frame = egui::Frame::default()
                    .stroke(ui.visuals().widgets.active.bg_stroke)
                    .fill(ui.visuals().extreme_bg_color)
                    .inner_margin(Margin {
                        left: 20,
                        right: 5,
                        top: 5,
                        bottom: 5,
                    });

                for i in 0..len {
                    let (_, dropped_payload) = ui.dnd_drop_zone::<ListDrag, ()>(frame, |ui| {
                        ui.horizontal(|ui| {
                            let response = ui
                                .dnd_drag_source(
                                    id.with("item").with(i),
                                    ListDrag { index: i, id },
                                    |ui| {
                                        ui.menu_button(i.to_string(), |ui| {
                                            if ui
                                                .button("Remove")
                                                .on_hover_text("Remove element")
                                                .clicked()
                                            {
                                                op = Some(ListOp::RemoveElement(i));
                                            }
                                            let up_enabled = i > 0;
                                            ui.add_enabled_ui(up_enabled, |ui| {
                                                if ui
                                                    .button("↑")
                                                    .on_hover_text("Move element up")
                                                    .clicked()
                                                {
                                                    op = Some(ListOp::MoveElementUp(i));
                                                }
                                            });
                                            let down_enabled =
                                                len.checked_sub(1).map(|l| i < l).unwrap_or(false);
                                            ui.add_enabled_ui(down_enabled, |ui| {
                                                if ui
                                                    .button("↓")
                                                    .on_hover_text("Move element down")
                                                    .clicked()
                                                {
                                                    op = Some(ListOp::MoveElementDown(i));
                                                }
                                            });
                                        });
                                    },
                                )
                                .response;
                            ui.add_space(10.0);
                            ui.vertical_centered_justified(|ui| {
                                let val = list.get_mut(i).unwrap();
                                changed |= show(type_reg, ui, id.with(i), val, None);
                            });
                            // Detect drops onto this item:
                            if let (Some(pointer), Some(hovered_payload)) = (
                                ui.input(|i| i.pointer.interact_pos()),
                                response.dnd_hover_payload::<ListDrag>(),
                            ) {
                                if hovered_payload.id.eq(&id) {
                                    let rect = response.rect;

                                    // Preview insertion:
                                    let stroke = egui::Stroke::new(1.0, Color32::WHITE);
                                    if hovered_payload.index == i {
                                        // We are dragged onto ourselves
                                        ui.painter().hline(rect.x_range(), rect.center().y, stroke);
                                    } else if pointer.y < rect.center().y {
                                        // Above us
                                        ui.painter().hline(rect.x_range(), rect.top(), stroke);
                                    } else {
                                        // Below us
                                        ui.painter().hline(rect.x_range(), rect.bottom(), stroke);
                                    }
                                }
                            }
                        });
                    });

                    if let Some(dragged_payload) = dropped_payload {
                        if dragged_payload.id.eq(&id) {
                            op = Some(ListOp::MoveFromTo(dragged_payload.index, i));
                        }
                    }
                }

                let Some(TypeInfo::List(info)) = list.get_represented_type_info() else {
                    return;
                };
                let error_id = id.with("error");

                // Respond to control interaction
                if let Some(op) = op {
                    match op {
                        ListOp::AddElement(i) => {
                            let default = get_default_value_for(type_reg, info.item_ty().id())
                                .map(|def| def.into_partial_reflect())
                                .or_else(|| list.get(i).map(|v| v.to_dynamic()));
                            if let Some(new_value) = default {
                                list.insert(i, new_value);
                            } else {
                                ui.data_mut(|data| data.insert_temp::<bool>(error_id, true));
                            }
                            changed = true;
                        }
                        ListOp::RemoveElement(i) => {
                            list.remove(i);
                            changed = true;
                        }
                        ListOp::MoveElementUp(i) => {
                            if let Some(prev_idx) = i.checked_sub(1) {
                                // Clone this element and insert it at its index - 1.
                                if let Some(element) = list.get(i) {
                                    let clone = element.to_dynamic();
                                    list.insert(prev_idx, clone);
                                }
                                // Remove the original, now at its index + 1.
                                list.remove(i + 1);
                                changed = true;
                            }
                        }
                        ListOp::MoveElementDown(i) => {
                            // Clone the next element and insert it at this index.
                            if let Some(next_element) = list.get(i + 1) {
                                let next_clone = next_element.to_dynamic();
                                list.insert(i, next_clone);
                            }
                            // Remove the original, now at i + 2.
                            list.remove(i + 2);
                            changed = true;
                        }
                        ListOp::MoveFromTo(from, to) => {
                            let element = list.remove(from);
                            if list.len() < to {
                                list.push(element);
                            } else {
                                list.insert(to, element);
                            }
                            changed = true;
                        }
                    }
                }

                // let error = ui.data_mut(|data| *data.get_temp_mut_or_default::<bool>(error_id));
                // if error {
                //     errors::no_default_value(ui, info.type_path());
                // }
                if ui.input(|input| input.pointer.any_down()) {
                    ui.data_mut(|data| data.insert_temp::<bool>(error_id, false));
                }
            });
        });

    changed
}

pub fn show_enum(
    type_reg: &TypeRegistry,
    ui: &mut egui::Ui,
    id: egui::Id,
    value: &mut dyn Enum,
) -> bool {
    let Some(bevy_reflect::TypeInfo::Enum(type_info)) = value.get_represented_type_info() else {
        return false;
    };
    let mut changed = false;
    let active_variant_idx = value.variant_index();
    let (columns, add_label) = if value.field_len() > 1 {
        (2, true)
    } else {
        (1, false)
    };
    // ui.with_layout(
    //     Layout::top_down(Align::Min).with_cross_justify(true),
    //     |ui| {
    if is_option_type(type_info) {
        egui::Grid::new(id.with("OPTIONAL"))
            .num_columns(2)
            .show(ui, |ui| {
                let mut enabled = active_variant_idx == 1;
                if ui
                    .checkbox(&mut enabled, ())
                    .on_hover_text("Optional type")
                    .clicked()
                {
                    if let Ok(new_val) = construct_default_variant(
                        type_reg,
                        type_info.variant_at(if enabled { 1 } else { 0 }).unwrap(),
                    ) {
                        value.apply(&new_val);
                    }
                    changed = true;
                }
                ui.with_layout(
                    Layout::top_down(Align::Min).with_cross_justify(true),
                    |ui| {
                        for i in 0..value.field_len() {
                            if let Some(field) = value.field_at_mut(i) {
                                changed |= show(type_reg, ui, id.with(i), field, None);
                            }
                        }
                    },
                );
            });
    } else if all_unit_variants(type_info) && type_info.variant_len() < 3 {
        ui.with_layout(
            Layout::top_down(Align::Min).with_cross_justify(true),
            |ui| {
                let width =
                    (ui.available_width() / type_info.variant_len() as f32 - 20.0).max(10.0);
                ui.btn_frame().show(ui, |ui| {
                    ui.scope_builder(ui.btn_frame_ui(), |ui| {
                        let spacing = ui.spacing().item_spacing;
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        let total = type_info.variant_len();
                        for (i, variant) in type_info.iter().enumerate() {
                            let variant_name = variant.name();
                            let is_active_variant = i == active_variant_idx;
                            let can_construct = variant_constructable(type_reg, variant).is_ok();
                            let clicked = ui
                                .add_enabled(
                                    can_construct,
                                    egui::Button::selectable(is_active_variant, variant_name)
                                        .min_size([width, 15.0].into())
                                        .corner_radius(
                                            ButtonGroupElement::from_index(i, total)
                                                .to_corner_radius(5),
                                        ),
                                )
                                .clicked();
                            if clicked {
                                if let Ok(new_val) = construct_default_variant(type_reg, variant) {
                                    changed = true;
                                    value.apply(&new_val);
                                }
                            }
                        }
                        ui.spacing_mut().item_spacing = spacing;
                    });
                });
                // egui::Grid::new(id.with("GRID"))
                //     .num_columns(type_info.variant_len())
                //     .show(ui, |ui| {
                //         for (i, variant) in type_info.iter().enumerate() {
                //             let variant_name = variant.name();
                //             let is_active_variant = i == active_variant_idx;
                //             let can_construct = variant_constructable(type_reg, variant).is_ok();
                //             let clicked = ui
                //                 .add_enabled(
                //                     can_construct,
                //                     egui::Button::selectable(is_active_variant, variant_name)
                //                         .min_size([width, 20.0].into()),
                //                 )
                //                 .clicked();
                //             if clicked {
                //                 if let Ok(new_val) = construct_default_variant(type_reg, variant) {
                //                     changed = true;
                //                     value.apply(&new_val);
                //                 }
                //             }
                //         }
                //     });
            },
        );
    } else {
        egui::ComboBox::new(id.with("select"), "")
            .width(ui.available_size_before_wrap().x)
            .selected_text(type_info.variant_names()[active_variant_idx])
            .show_ui(ui, |ui| {
                for (i, variant) in type_info.iter().enumerate() {
                    let variant_name = variant.name();
                    let is_active_variant = i == active_variant_idx;
                    let can_construct = variant_constructable(type_reg, variant).is_ok();
                    let clicked = ui
                        .add_enabled(
                            can_construct,
                            egui::Button::selectable(is_active_variant, variant_name),
                        )
                        .clicked();
                    if clicked {
                        if let Ok(new_val) = construct_default_variant(type_reg, variant) {
                            changed = true;
                            value.apply(&new_val);
                        }
                    }
                }
            });
        let enum_padding_x = inline_tweak::tweak!(0.0);
        let enum_padding_y = inline_tweak::tweak!(40.0);
        if value.field_len() == 0 {
            return changed;
        }
        egui::Grid::new(id.with("struct"))
            .striped(true)
            .num_columns(columns)
            .spacing([enum_padding_x, enum_padding_y])
            .show(ui, |ui| {
                for i in 0..value.field_len() {
                    if add_label {
                        if let Some(name) = value.name_at(i) {
                            ui.label(name);
                        } else {
                            ui.label(i.to_string());
                        }
                    }
                    if let Some(field) = value.field_at_mut(i) {
                        ui.with_layout(egui::Layout::top_down_justified(egui::Align::Min), |ui| {
                            changed |= show(type_reg, ui, id.with(i), field, None);
                        });
                    }
                    ui.end_row();
                }
            });
    }
    //     },
    // );

    changed
}

fn variant_constructable<'a>(
    type_registry: &TypeRegistry,
    variant: &'a VariantInfo,
) -> Result<(), Vec<&'a str>> {
    let type_id_is_constructable = |type_id: TypeId| {
        type_registry
            .get_type_data::<ReflectDefault>(type_id)
            .is_some()
    };

    let unconstructable_fields: Vec<&'a str> = match variant {
        VariantInfo::Struct(variant) => variant
            .iter()
            .filter_map(|field| {
                (!type_id_is_constructable(field.type_id())).then_some(field.type_path())
            })
            .collect(),
        VariantInfo::Tuple(variant) => variant
            .iter()
            .filter_map(|field| {
                (!type_id_is_constructable(field.type_id())).then_some(field.type_path())
            })
            .collect(),
        VariantInfo::Unit(_) => return Ok(()),
    };

    if unconstructable_fields.is_empty() {
        Ok(())
    } else {
        Err(unconstructable_fields)
    }
}

fn construct_default_variant(
    type_reg: &TypeRegistry,
    variant: &VariantInfo,
) -> Result<DynamicEnum, ()> {
    let dynamic_variant = match variant {
        VariantInfo::Struct(struct_info) => {
            let mut dynamic_struct = DynamicStruct::default();
            for field in struct_info.iter() {
                let field_default_value = match get_default_value_for(type_reg, field.type_id()) {
                    Some(value) => value,
                    None => {
                        return Err(());
                    }
                };
                dynamic_struct.insert_boxed(field.name(), field_default_value.to_dynamic());
            }
            DynamicVariant::Struct(dynamic_struct)
        }
        VariantInfo::Tuple(tuple_info) => {
            let mut dynamic_tuple = DynamicTuple::default();
            for field in tuple_info.iter() {
                let field_default_value = match get_default_value_for(type_reg, field.type_id()) {
                    Some(value) => value,
                    None => {
                        return Err(());
                    }
                };
                dynamic_tuple.insert_boxed(field_default_value.to_dynamic());
            }
            DynamicVariant::Tuple(dynamic_tuple)
        }
        VariantInfo::Unit(_) => DynamicVariant::Unit,
    };
    let dynamic_enum = DynamicEnum::new(variant.name(), dynamic_variant);
    Ok(dynamic_enum)
}

fn get_default_value_for(type_reg: &TypeRegistry, type_id: TypeId) -> Option<Box<dyn Reflect>> {
    if let Some(reflect_default) = type_reg.get_type_data::<ReflectDefault>(type_id) {
        return Some(reflect_default.default());
    }

    None
}
