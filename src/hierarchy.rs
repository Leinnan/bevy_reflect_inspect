use bevy_app::{Plugin, PostStartup, Update};
use bevy_ecs::{
    component::{Component, ComponentId},
    entity::{ContainsEntity, Entity},
    entity_disabling::Disabled,
    hierarchy::Children,
    lifecycle::RemovedComponents,
    name::Name,
    prelude::ChildOf,
    query::{Added, Allow, Changed, Or, Spawned, With},
    reflect::AppTypeRegistry,
    relationship::RelationshipSourceCollection,
    resource::Resource,
    schedule::{
        common_conditions::resource_changed, BoxedCondition, IntoScheduleConfigs, SystemCondition,
    },
    system::{Commands, In, IntoSystem, Query, Res, ResMut},
    world::{EntityMut, EntityRef, FromWorld, World},
};
use bevy_egui::{EguiContext, EguiPrimaryContextPass, PrimaryEguiContext};
use bevy_log::warn;
use bevy_platform::collections::{HashMap, HashSet};
use bevy_reflect::{GetTypeRegistration, Reflect, ReflectFromPtr};
use egui::{Id, Layout, RichText, Sense, TextBuffer, Ui, Vec2};
use egui_extras::TableBuilder;
use std::{any::TypeId, borrow::Cow, sync::Mutex};

#[derive(Default)]
pub struct HierarchyPlugin {
    condition: Mutex<Option<BoxedCondition>>,
}

impl HierarchyPlugin {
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

impl Plugin for HierarchyPlugin {
    fn build(&self, app: &mut bevy_app::App) {
        let condition = self.condition.lock().unwrap().take();
        let mut system = (hierarchy_window, hierarchy_preview_window).into_configs();
        if let Some(condition) = condition {
            system.run_if_dyn(condition);
        }
        app.register_type::<Hierarchy>();
        app.register_type::<NameMappings>();
        app.register_type::<HierarchyInspectorSettings>();
        app.init_resource::<Hierarchy>();
        app.init_resource::<NameMappings>();
        app.add_systems(PostStartup, |mut cmd: Commands| {
            cmd.run_system_cached(NameMappings::add_by_type_impl::<Name>);
        });
        app.init_resource::<HierarchyInspectorSettings>();
        app.add_systems(
            Update,
            (
                Hierarchy::remove_not_existing,
                Hierarchy::add_just_spawned,
                Hierarchy::update_removed,
                Hierarchy::update_changed,
                Hierarchy::update_fields_visibility
                    .run_if(resource_changed::<HierarchyInspectorSettings>),
            ),
        );
        app.add_systems(EguiPrimaryContextPass, system);
    }
}

#[derive(Clone, Reflect, Resource)]
pub struct HierarchyList {
    pub entries: HashMap<Entity, Entry>,
}

#[derive(Clone, Reflect, Resource, Default)]
pub struct Hierarchy {
    pub entries: HashMap<Entity, Entry>,
    pub matching_entries: usize,
    visible_entries: Vec<Entity>,
    pub show_disabled: bool,
}

#[derive(Clone, Resource)]
pub struct EntityInspector {
    pub entity: Entity,
    pub components_preview: Vec<ComponentPreview>,
    pub name: String,
    pub egui_context: EguiContext,
}

impl Hierarchy {
    pub fn recount(&mut self) {
        self.update_entries_matching();
        self.count_matching_entries();
        self.count_visible_entries();
    }
    pub fn get_depth(&self, entity: Entity, start: u8) -> u8 {
        let Some(entry) = self.entries.get(&entity) else {
            return start;
        };
        if let Some(parent) = entry.parent {
            self.get_depth(parent, start + 1)
        } else {
            start
        }
    }
    pub fn apply_action(&mut self, action: HierarchyAction) {
        match action {
            HierarchyAction::None | HierarchyAction::Select(_) => {}
            HierarchyAction::Expand(entity) => {
                if let Some(entry) = self.entries.get_mut(&entity) {
                    entry.expanded = true;
                }
                self.count_visible_entries();
            }
            HierarchyAction::Collapse(entity) => {
                if let Some(entry) = self.entries.get_mut(&entity) {
                    entry.expanded = false;
                }
                self.count_visible_entries();
            }
            HierarchyAction::ToggleExpanded(entity) => {
                if let Some(entry) = self.entries.get_mut(&entity) {
                    entry.expanded = !entry.expanded;
                }
                self.count_visible_entries();
            }
        }
    }

    pub fn count_visible_entries(&mut self) {
        let show_disabled = self.show_disabled;
        self.visible_entries.clear();
        let mut root_entries = vec![];
        for e in self.entries.values() {
            if e.parent.is_some() {
                continue;
            }
            if e.filter_match == FilterMatch::NoMatch
                || !show_disabled && e.filter_match == FilterMatch::Disabled
            {
                continue;
            }
            root_entries.push((e.id, e.spawn_tick));
        }
        root_entries.sort_unstable_by(|a, b| a.1.cmp(&b.1));
        for (id, _) in root_entries {
            Self::add_visible_children(&self.entries, id, &mut self.visible_entries, show_disabled);
        }
    }

    fn add_visible_children(
        entries: &HashMap<Entity, Entry>,
        parent_id: Entity,
        target: &mut Vec<Entity>,
        show_disabled: bool,
    ) {
        let Some(e) = entries.get(&parent_id) else {
            return;
        };
        if e.filter_match == FilterMatch::NoMatch
            || !show_disabled && e.filter_match == FilterMatch::Disabled
        {
            return;
        }
        target.push(e.id);
        if !e.expanded {
            return;
        }
        for c in e.children.iter() {
            Self::add_visible_children(entries, c, target, show_disabled);
        }
    }

    pub fn count_matching_entries(&mut self) {
        self.matching_entries = self
            .entries
            .values()
            .filter(|entry| entry.filter_match == FilterMatch::Match)
            .count();
    }

    pub fn update_entries_matching(&mut self) {
        let mut to_change = vec![];
        for entry in self.entries.values() {
            if entry.filter_match == FilterMatch::NoMatch {
                continue;
            }
            // Check parent and all ancestors recursively
            let mut current_parent = entry.parent;
            while let Some(parent_id) = current_parent {
                let Some(parent_entry) = self.entries.get(&parent_id) else {
                    break;
                };
                if parent_entry.filter_match == FilterMatch::NoMatch {
                    to_change.push(parent_entry.id);
                }
                current_parent = parent_entry.parent;
            }
        }
        for id in to_change {
            let Some(entry) = self.entries.get_mut(&id) else {
                continue;
            };
            entry.filter_match = FilterMatch::MatchInChild;
        }
    }
}

#[derive(Debug, Clone, Reflect, Resource, Default)]
pub struct HierarchyInspectorSettings {
    pub filter: HierarchyFilter,
}

impl HierarchyInspectorSettings {
    #[inline]
    pub fn get_filter_status(&self, entity_ref: &EntityRef) -> FilterMatch {
        if entity_ref.contains::<Disabled>() {
            FilterMatch::Disabled
        } else if self.filter.match_filter(&entity_ref) {
            FilterMatch::Match
        } else {
            FilterMatch::NoMatch
        }
    }
    pub fn add_type<T: GetTypeRegistration + Component>(world: &mut World) {
        let component_id = world.component_id::<T>();
        let component_id = component_id.unwrap_or(world.register_component::<T>());

        world
            .resource_mut::<HierarchyInspectorSettings>()
            .filter
            .options
            .insert(
                component_id,
                T::get_type_registration()
                    .type_info()
                    .type_path_table()
                    .short_path()
                    .into(),
            );
    }
    pub fn add_type_default_filter_without<T: GetTypeRegistration + Component>(world: &mut World) {
        let component_id = world.component_id::<T>();
        let component_id = component_id.unwrap_or(world.register_component::<T>());
        let Some(mut settings) = world.get_resource_mut::<HierarchyInspectorSettings>() else {
            return;
        };
        settings.filter.add_option(
            component_id,
            T::get_type_registration()
                .type_info()
                .type_path_table()
                .short_path()
                .into(),
        );
        settings.filter.toggle_without(component_id);
    }
}

#[derive(Debug, Clone, Reflect)]
pub struct HierarchyFilter {
    pub with: HashSet<ComponentId>,
    pub without: HashSet<ComponentId>,
    pub options: HashMap<ComponentId, Cow<'static, str>>,
    pub text: String,
}

impl Default for HierarchyFilter {
    fn default() -> Self {
        let mut s = Self {
            with: Default::default(),
            without: Default::default(),
            options: Default::default(),
            text: Default::default(),
        };
        s.update_text();
        s
    }
}

impl HierarchyFilter {
    pub fn match_filter(&self, reference: &EntityRef) -> bool {
        for component_id in &self.with {
            if !reference.contains_id(*component_id) {
                return false;
            }
        }
        for component_id in &self.without {
            if reference.contains_id(*component_id) {
                return false;
            }
        }
        true
    }
    pub fn has_any(&self) -> bool {
        !self.with.is_empty() || !self.without.is_empty()
    }
    pub fn reset(&mut self) {
        self.with.clear();
        self.without.clear();
        self.update_text();
    }
    pub fn update_text(&mut self) {
        if self.with.is_empty() && self.without.is_empty() {
            self.text = "No filters".to_string();
            return;
        }
        self.text = "Filters: ".to_string();
        if !self.with.is_empty() {
            self.text.push_str("with ");
            let mut is_first = true;
            for component_id in &self.with {
                let Some(s) = self.options.get(component_id) else {
                    continue;
                };
                if !is_first {
                    self.text.push(',');
                    self.text.push(' ');
                }
                self.text.push_str(s.as_str());
                is_first = false;
            }
        }
        if !self.without.is_empty() {
            if !self.with.is_empty() {
                self.text.push_str(" and ");
            }
            self.text.push_str("without ");
            let mut is_first = true;
            for component_id in &self.without {
                let Some(s) = self.options.get(component_id) else {
                    continue;
                };
                if !is_first {
                    self.text.push(',');
                    self.text.push(' ');
                }
                self.text.push_str(s.as_str());
                is_first = false;
            }
        }
    }
    pub fn add_option(&mut self, component_id: ComponentId, name: Cow<'static, str>) {
        self.options.insert(component_id, name);
    }
    pub fn toggle_with(&mut self, component_id: ComponentId) {
        if self.with.contains(&component_id) {
            self.with.remove(&component_id);
        } else {
            if self.without.contains(&component_id) {
                self.without.remove(&component_id);
            }
            self.with.insert(component_id);
        }
        self.update_text();
    }

    pub fn toggle_without(&mut self, component_id: ComponentId) {
        if self.without.contains(&component_id) {
            self.without.remove(&component_id);
        } else {
            if self.with.contains(&component_id) {
                self.with.remove(&component_id);
            }
            self.without.insert(component_id);
        }
        self.update_text();
    }
}

#[derive(Debug, Clone, Reflect, Default, PartialEq, Eq, Hash)]
pub enum FilterMatch {
    #[default]
    Match,
    MatchInChild,
    NoMatch,
    Disabled,
}

impl Hierarchy {
    // fn update_existing_fields(
    //     mut entries: ResMut<Hierarchy>,
    //     mappings: Res<NameMappings>,
    //     settings: Res<HierarchyInspectorSettings>,
    //     q: Query<EntityRef, Allow<Disabled>>,
    //     ticks: SystemChangeTick,
    //     mut last_run: Local<Tick>,
    // ) {
    //     let this_run = ticks.this_run();
    //     let mut recount = false;
    //     for entry in entries.entries.values_mut() {
    //         let Ok(entity_ref) = q.get(entry.id) else {
    //             continue;
    //         };
    //         if entity_ref.archetype().components().iter().any(|c| {
    //             entity_ref
    //                 .get_change_ticks_by_id(*c)
    //                 .is_some_and(|change| change.is_changed(*last_run, this_run))
    //         }) {
    //             entry.update(&entity_ref, &settings, &mappings);
    //             recount = true;
    //         }
    //     }
    //     if recount {
    //         entries.recount();
    //     }
    //     *last_run = this_run;
    // }
    fn update_fields_visibility(
        mut entries: ResMut<Hierarchy>,
        settings: Res<HierarchyInspectorSettings>,
        q: Query<EntityRef, Allow<Disabled>>,
    ) {
        for entry in entries.entries.values_mut() {
            let Ok(entity_ref) = q.get(entry.id) else {
                continue;
            };
            entry.filter_match = settings.get_filter_status(&entity_ref);
        }
        entries.recount();
    }
    fn remove_not_existing(mut entries: ResMut<Hierarchy>, q: Query<(), Allow<Disabled>>) {
        let length = entries.entries.len();
        entries.entries.retain(|k, _| q.contains(*k));
        if length != entries.entries.len() {
            entries.recount();
        }
    }
    fn add_just_spawned(
        mut entries: ResMut<Hierarchy>,
        q: Query<EntityRef, (Spawned, Allow<Disabled>)>,
        mappings: Res<NameMappings>,
        settings: Res<HierarchyInspectorSettings>,
    ) {
        if q.is_empty() {
            return;
        }
        for entity_ref in q.iter() {
            let entity = entity_ref.id();
            let name = mappings.get_name(&entity_ref);
            let expanded = entries
                .entries
                .get(&entity)
                .map_or(false, |entry| entry.expanded);
            let filter_match = settings.get_filter_status(&entity_ref);
            let children = match entity_ref.get::<Children>() {
                Some(c) => c.iter().cloned().collect(),
                None => Vec::new(),
            };
            let parent = entity_ref.get::<ChildOf>().map(|p| p.0);
            entries.entries.insert(
                entity,
                Entry {
                    id: entity,
                    name,
                    parent,
                    expanded,
                    filter_match,
                    spawn_tick: entity_ref.spawn_tick().get(),
                    children,
                },
            );
        }
        entries.recount();
    }
    fn update_removed(
        q: Query<EntityRef, Allow<Disabled>>,
        mut removed: RemovedComponents<Disabled>,
        mappings: Res<NameMappings>,
        settings: Res<HierarchyInspectorSettings>,
        mut entries: ResMut<Hierarchy>,
    ) {
        if removed.is_empty() {
            return;
        }
        for entity in removed.read() {
            let Ok(entity_ref) = q.get(entity) else {
                continue;
            };

            let entity = entity_ref.id();
            let Some(entry) = entries.entries.get_mut(&entity) else {
                continue;
            };
            entry.update(&entity_ref, &settings, &mappings);
            // let name = mappings.get_name(&entity_ref);
            // let expanded = entries
            //     .entries
            //     .get(&entity)
            //     .map_or(false, |entry| entry.expanded);
            // let filter_match = settings.get_filter_status(&entity_ref);
            // let childrens = match entity_ref.get::<Children>() {
            //     Some(c) => c.iter().cloned().collect(),
            //     None => Vec::new(),
            // };
            // let parent = entity_ref.get::<ChildOf>().map(|p| p.0);

            // entries.entries.insert(
            //     entity,
            //     Entry {
            //         id: entity,
            //         name,
            //         parent,
            //         expanded,
            //         filter_match,
            //         spawn_tick: entity_ref.spawn_tick().get(),
            //         childrens,
            //     },
            // );
        }
        entries.recount();
    }
    fn update_changed(
        mappings: Res<NameMappings>,
        settings: Res<HierarchyInspectorSettings>,
        mut entries: ResMut<Hierarchy>,
        q: Query<
            EntityRef,
            (
                Or<(
                    Changed<ChildOf>,
                    Changed<Children>,
                    Added<ChildOf>,
                    Added<Children>,
                    Added<Disabled>,
                )>,
                Allow<Disabled>,
            ),
        >,
    ) {
        if q.is_empty() {
            return;
        }
        for entity_ref in q.iter() {
            let entity = entity_ref.id();
            let Some(entry) = entries.entries.get_mut(&entity) else {
                continue;
            };
            entry.update(&entity_ref, &settings, &mappings);
        }
        entries.recount();
    }
}

#[derive(Debug, Clone, Reflect)]
pub struct Entry {
    pub id: Entity,
    pub name: Cow<'static, str>,
    pub parent: Option<Entity>,
    pub expanded: bool,
    pub filter_match: FilterMatch,
    pub spawn_tick: u32,
    pub children: Vec<Entity>,
}

impl Entry {
    #[inline]
    pub fn is_disabled(&self) -> bool {
        self.filter_match == FilterMatch::Disabled
    }
    #[inline]
    pub fn has_childern(&self) -> bool {
        !self.children.is_empty()
    }

    #[inline]
    fn update(
        &mut self,
        entity_ref: &EntityRef<'_>,
        settings: &HierarchyInspectorSettings,
        name_mappings: &NameMappings,
    ) {
        self.filter_match = settings.get_filter_status(entity_ref);
        self.name = name_mappings.get_name(entity_ref);
        self.parent = entity_ref.get::<ChildOf>().map(|child_of| child_of.0);
        match entity_ref.get::<Children>() {
            Some(c) => {
                self.children.clear();
                self.children.extend_from_iter(c.iter().copied());
            }
            None => self.children.clear(),
        };
    }
}

#[derive(Clone)]
pub struct TypeToFunctionMapping {
    function: fn(&EntityRef) -> Cow<'static, str>,
    component_id: ComponentId,
    weight: u8,
}

#[derive(Resource, Clone, Reflect)]
pub struct NameMappings {
    type_to_name: HashMap<usize, Cow<'static, str>>,
    #[reflect(ignore)]
    type_to_fn: Vec<TypeToFunctionMapping>,
}

pub trait NameMappingComponent: GetTypeRegistration + Component {
    fn order() -> u8;
    const NAME_MAPPING_FUNCTION: fn(&EntityRef) -> Cow<'static, str>;
}

impl NameMappingComponent for Name {
    fn order() -> u8 {
        50
    }
    const NAME_MAPPING_FUNCTION: fn(&EntityRef) -> Cow<'static, str> = |entity_ref: &EntityRef| {
        Cow::Owned(format!(
            "{} ({})",
            entity_ref
                .get::<Name>()
                .map(|name| name.as_str())
                .unwrap_or_default(),
            entity_ref.entity()
        ))
    };
}

impl FromWorld for NameMappings {
    fn from_world(world: &mut World) -> Self {
        let associations = &[
            ("bevy_window::window::PrimaryWindow", "Primary Window"),
            (
                "bevy_core_pipeline::core_3d::camera_3d::Camera3d",
                "Camera3d",
            ),
            (
                "bevy_core_pipeline::core_2d::camera_2d::Camera2d",
                "Camera2d",
            ),
            ("bevy_pbr::light::point_light::PointLight", "PointLight"),
            (
                "bevy_pbr::light::directional_light::DirectionalLight",
                "DirectionalLight",
            ),
            ("bevy_text::text::Text", "Text"),
            ("bevy_ui::ui_node::Node", "Node"),
            (
                "bevy_asset::handle::Handle<bevy_pbr::pbr_material::StandardMaterial>",
                "Pbr Mesh",
            ),
            ("bevy_window::window::Window", "Window"),
            ("bevy_ecs::observer::runner::ObserverState", "Observer"),
            ("bevy_window::monitor::Monitor", "Monitor"),
            ("bevy_picking::pointer::PointerId", "Pointer"),
        ];
        let mut mappings = HashMap::default();
        for component in world.components().iter_registered() {
            let Some(name) = associations.iter().find_map(|&(name, matches)| {
                (name.as_bytes().eq(component.name().as_bytes())).then_some(matches)
            }) else {
                continue;
            };
            mappings.insert(component.id().index(), name.into());
        }

        let mut result = NameMappings {
            type_to_name: mappings,
            type_to_fn: Vec::new(),
        };
        result.add_typed(
            world.register_component::<Name>(),
            Name::order(),
            Name::NAME_MAPPING_FUNCTION,
        );
        result
    }
}
impl NameMappings {
    pub fn add_by_type<T: GetTypeRegistration + Component>(
        In(name): In<String>,
        world: &mut World,
    ) {
        let component_id = world.component_id::<T>();
        let component_id = component_id.unwrap_or(world.register_component::<T>());

        let Some(mut mappings) = world.get_resource_mut::<NameMappings>() else {
            bevy_log::error!(
                "No mappings resource exists, cannot add mapping for type {}",
                std::any::type_name::<T>()
            );
            return;
        };
        if mappings.type_to_name.contains_key(&component_id.index()) {
            bevy_log::warn!(
                "Mapping already exists for type {}, remove old one",
                std::any::type_name::<T>()
            );
            mappings.type_to_name.remove(&component_id.index());
        }
        mappings.add(component_id, name.into());
        let length = mappings.type_to_name.len();
        bevy_log::info!(
            "New name mapping added for type {}, new length: {}",
            std::any::type_name::<T>(),
            length
        );
    }
    pub fn add(&mut self, component_id: ComponentId, display_name: Cow<'static, str>) {
        self.type_to_name.insert(component_id.index(), display_name);
        self.sort();
    }

    pub fn add_typed(
        &mut self,
        component_id: ComponentId,
        weight: u8,
        function: fn(&EntityRef<'_>) -> Cow<'static, str>,
    ) {
        if let Some((index, _)) = self
            .type_to_fn
            .iter()
            .enumerate()
            .find(|(_, m)| m.component_id == component_id)
        {
            bevy_log::warn!("Mapping already exists, remove old one",);
            self.type_to_fn.remove(index);
        }
        self.type_to_fn.push(TypeToFunctionMapping {
            function,
            component_id: component_id,
            weight,
        });

        self.sort();
    }

    pub fn add_by_type_impl<T: NameMappingComponent>(world: &mut World) {
        let component_id = world.component_id::<T>();
        let component_id = component_id.unwrap_or(world.register_component::<T>());
        let Some(mut mappings) = world.get_resource_mut::<NameMappings>() else {
            bevy_log::error!(
                "No mappings resource exists, cannot add mapping for type {}",
                std::any::type_name::<T>()
            );
            return;
        };
        mappings.add_typed(component_id, T::order(), T::NAME_MAPPING_FUNCTION);
        let length = mappings.type_to_fn.len();
        bevy_log::info!(
            "New mapping added for type {}, new lenght: {}",
            std::any::type_name::<T>(),
            length
        );
    }

    pub fn add_by_type_fn<T: GetTypeRegistration + Component>(
        In((function, weight)): In<(fn(&EntityRef) -> Cow<'static, str>, u8)>,
        world: &mut World,
    ) {
        let component_id = world.component_id::<T>();
        let component_id = component_id.unwrap_or(world.register_component::<T>());
        let Some(mut mappings) = world.get_resource_mut::<NameMappings>() else {
            bevy_log::error!(
                "No mappings resource exists, cannot add mapping for type {}",
                std::any::type_name::<T>()
            );
            return;
        };
        mappings.add_typed(component_id, weight, function);
        let length = mappings.type_to_fn.len();
        bevy_log::info!(
            "New mapping added for type {}, new lenght: {}",
            std::any::type_name::<T>(),
            length
        );
    }

    pub fn sort(&mut self) {
        self.type_to_fn.sort_by_key(|mapping| mapping.weight);
    }

    pub fn get_name(&self, entity_ref: &EntityRef) -> Cow<'static, str> {
        for k in &self.type_to_fn {
            if entity_ref.contains_id(k.component_id) {
                return (k.function)(entity_ref);
            }
        }
        for arc in entity_ref.archetype().components() {
            if let Some(name) = self.type_to_name.get(&arc.index()) {
                return name.clone();
            }
        }
        format!("Entity {}", entity_ref.entity()).into()
    }
}

pub fn hierarchy_window(
    q: Query<&mut EguiContext, With<PrimaryEguiContext>>,
    mut settings: ResMut<HierarchyInspectorSettings>,
    mut hierarchy: ResMut<Hierarchy>,
    inspector: Option<Res<EntityInspector>>,
    mut commands: Commands,
) {
    let Ok(egui_context) = q.single() else {
        return;
    };
    let active_entity = inspector.as_ref().map(|inspector| inspector.entity);
    let mut egui_context = egui_context.clone();
    let mut hierarchy_action = HierarchyAction::None;
    egui::Window::new("Hierarchy")
        .min_height(150.0)
        .min_width(200.0)
        .hscroll(true)
        .vscroll(false)
        .show(egui_context.get_mut(), |ui| {
            ui.with_layout(
                Layout::bottom_up(egui::Align::Min).with_cross_justify(true),
                |ui| {
                    let filter_text = settings.filter.text.clone();
                    ui.menu_button(filter_text, |ui| {
                        if ui
                            .toggle_value(
                                &mut hierarchy.show_disabled,
                                egui::RichText::new("Show Disabled Entities"),
                            )
                            .on_hover_text(
                                "When enabled it will show disabled entities in the hierarchy view",
                            )
                            .clicked()
                        {
                            hierarchy.recount();
                        }
                        egui::Grid::new("filter_grid")
                            .num_columns(3)
                            .spacing(Vec2::new(0.0, 10.0))
                            .striped(true)
                            .show(ui, |ui| {
                                for (cid, id) in &settings.filter.options.clone() {
                                    ui.label(id.as_str());
                                    if ui
                                        .add_enabled(
                                            true,
                                            egui::Button::selectable(
                                                settings.filter.with.contains(cid),
                                                "With",
                                            ),
                                        )
                                        .clicked()
                                    {
                                        settings.filter.toggle_with(*cid);
                                    }
                                    if ui
                                        .add_enabled(
                                            true,
                                            egui::Button::selectable(
                                                settings.filter.without.contains(cid),
                                                "Without",
                                            ),
                                        )
                                        .clicked()
                                    {
                                        settings.filter.toggle_without(*cid);
                                    }
                                    ui.end_row();
                                }
                            });
                        if settings.filter.has_any() && ui.button("Reset").clicked() {
                            settings.filter.reset();
                        }
                    });
                    ui.separator();
                    ui.label(format!(
                        "{} out of {} matching entities",
                        hierarchy.matching_entries,
                        hierarchy.entries.len()
                    ));
                    ui.add_space(10.0);
                    hierarchy_action = draw_hierarchy(ui, &hierarchy, active_entity);
                },
            );
        });
    if let Some(entity) = hierarchy_action.get_entity_if_select_action() {
        commands.run_system_cached_with(build_preview_window, entity);
    }
    hierarchy.apply_action(hierarchy_action);
}

fn build_preview_window(In(entity): In<Entity>, world: &mut World) {
    world.remove_resource::<EntityInspector>();
    let type_registry = world.resource::<AppTypeRegistry>().0.clone();
    let type_registry = type_registry.read();
    let name = world
        .resource::<Hierarchy>()
        .entries
        .get(&entity)
        .map(|e| format!("{} Inspector", e.name))
        .unwrap_or("Inspector".to_string());
    let entry = match world.get_entity(entity) {
        Ok(e) => e,
        Err(_) => {
            return;
        }
    };
    let components_preview = entry
        .archetype()
        .components()
        .iter()
        .flat_map(|c| {
            let Some(component_info) = world.components().get_info(*c) else {
                return None;
            };
            let Some(type_id) = component_info.type_id() else {
                return Some(ComponentPreview::Basic(
                    disqualified::ShortName(component_info.name().trim()).to_string(),
                    "No type Id in component info".to_string(),
                ));
            };
            let Some(registration) = type_registry.get(type_id) else {
                return Some(ComponentPreview::Basic(
                    disqualified::ShortName(component_info.name().trim()).to_string(),
                    "Unknown Type".to_string(),
                ));
            };
            let Some(reflect_from_ptr) = registration.data::<ReflectFromPtr>() else {
                return Some(ComponentPreview::Basic(
                    registration.type_info().ty().short_path().to_string(),
                    "Missing ReflectFromPtr".to_string(),
                ));
            };
            let full_name = registration.type_info().ty().path().to_string();
            let short = registration.type_info().ty().short_path().to_string();
            let docs = registration.type_info().docs().map(|docs| docs.to_string());
            Some(ComponentPreview::Complete(
                *c,
                type_id,
                component_info.layout().size(),
                full_name,
                reflect_from_ptr.clone(),
                short,
                docs,
            ))
        })
        .collect::<Vec<_>>();
    let egui_context = world
        .query_filtered::<&mut EguiContext, With<PrimaryEguiContext>>()
        .single(world);

    let Ok(egui_context) = egui_context else {
        warn!("No EguiContext found");
        return;
    };
    let egui_context = egui_context.clone();
    world.insert_resource(EntityInspector {
        entity,
        components_preview,
        name,
        egui_context,
    });
}

#[derive(Clone)]
pub enum ComponentPreview {
    Basic(String, String),
    Complete(
        ComponentId,
        TypeId,
        usize,
        String,
        ReflectFromPtr,
        String,
        Option<String>,
    ),
}

pub fn hierarchy_preview_window(
    entity_inspector: Option<ResMut<EntityInspector>>,
    registry: Res<AppTypeRegistry>,
    mut q: Query<EntityMut, Allow<Disabled>>,
) {
    let Some(mut entity_inspector) = entity_inspector else {
        return;
    };

    let Ok(mut entry) = q.get_mut(entity_inspector.entity) else {
        return;
    };
    let ctx = entity_inspector.egui_context.get_mut().clone();
    let type_registry = registry.read();
    egui::Window::new(&entity_inspector.name)
        .id("HierarchyPreview".into())
        .min_height(150.0)
        .min_width(200.0)
        .vscroll(true)
        .hscroll(true)
        .show(&ctx, |ui| {
            ui.with_layout(Layout::top_down_justified(egui::Align::Min), |ui| {
                if entity_inspector.components_preview.is_empty() {
                    ui.label("No components found");
                    return;
                }
                for component in &entity_inspector.components_preview {
                    let component = match component {
                        ComponentPreview::Basic(t, hover) => {
                            ui.label(RichText::new(t).size(16.0)).on_hover_text(hover);
                            continue;
                        }
                        ComponentPreview::Complete(
                            component_id,
                            type_id,
                            s,
                            ss,
                            sss,
                            ssss,
                            sssss,
                        ) => (component_id, type_id, s, ss, sss, ssss, sssss),
                    };
                    let text = RichText::new(component.5).size(16.0);
                    let hover_text = match component.6 {
                        Some(docs) => docs,
                        None => component.3,
                    };

                    if (*component.2) == 0 {
                        ui.label(text).on_hover_text(hover_text);
                        continue;
                    }
                    let header = egui::CollapsingHeader::new(text).id_salt(component.0);

                    let Ok(c) = entry.get_mut_by_id(*component.0) else {
                        continue;
                    };
                    let mut value = c.map_unchanged(|ptr| {
                        // SAFETY: ptr is of type type_id as required in safety contract, type_id was checked above
                        unsafe { component.4.as_reflect_mut(ptr) }
                    });
                    header
                        .show(ui, |ui| {
                            crate::show(
                                &type_registry,
                                ui,
                                Id::new(component.0).with(component.0.index()),
                                value.as_partial_reflect_mut(),
                                None,
                            );
                        })
                        .header_response
                        .on_hover_text(hover_text);
                }
            });
        });
}
pub fn hierarchy_preview_window_old(world: &mut World) {
    let egui_context = world
        .query_filtered::<&mut EguiContext, With<PrimaryEguiContext>>()
        .single(world);

    let Ok(egui_context) = egui_context else {
        return;
    };
    let mut egui_context = egui_context.clone();

    let Some(entity_inspector) = world.get_resource::<EntityInspector>() else {
        return;
    };
    let entity_inspector = entity_inspector.clone();
    let Some(name) = world
        .resource::<Hierarchy>()
        .entries
        .get(&entity_inspector.entity)
        .map(|e| format!("{} Inspector", e.name))
    else {
        return;
    };
    let type_registry = world.resource::<AppTypeRegistry>().0.clone();
    let type_registry = type_registry.read();
    egui::Window::new(name)
        .id("HierarchyPreview".into())
        .min_height(150.0)
        .min_width(200.0)
        .vscroll(false)
        .hscroll(true)
        .show(egui_context.get_mut(), |ui| {
            ui.with_layout(Layout::top_down_justified(egui::Align::Min), |ui| {
                if entity_inspector.components_preview.is_empty() {
                    ui.label("No components found");
                    return;
                }
                let Ok(mut entry) = world.get_entity_mut(entity_inspector.entity) else {
                    return;
                };
                for component in &entity_inspector.components_preview {
                    let component = match component {
                        ComponentPreview::Basic(t, hover) => {
                            ui.label(RichText::new(t).size(16.0).weak())
                                .on_hover_text(hover);
                            continue;
                        }
                        ComponentPreview::Complete(
                            component_id,
                            type_id,
                            s,
                            ss,
                            sss,
                            ssss,
                            sssss,
                        ) => (component_id, type_id, s, ss, sss, ssss, sssss),
                    };
                    let text = RichText::new(component.5).size(16.0);
                    let hover_text = match component.6 {
                        Some(docs) => docs,
                        None => component.3,
                    };

                    let header = egui::CollapsingHeader::new(text).id_salt(component.0);
                    if (*component.2) == 0 {
                        header
                            .icon(|_, _, _| {})
                            .open(Some(false))
                            .show(ui, |_| {})
                            .header_response
                            .on_hover_text(hover_text);
                        continue;
                    }

                    let Ok(c) = entry.get_mut_by_id(*component.0) else {
                        continue;
                    };
                    let mut value = c.map_unchanged(|ptr| {
                        // SAFETY: ptr is of type type_id as required in safety contract, type_id was checked above
                        unsafe { component.4.as_reflect_mut(ptr) }
                    });
                    header
                        .show(ui, |ui| {
                            crate::show(
                                &type_registry,
                                ui,
                                Id::new(component.0).with(component.0.index()),
                                value.as_partial_reflect_mut(),
                                None,
                            );
                        })
                        .header_response
                        .on_hover_text(hover_text);
                }
            });
        });
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum HierarchyAction {
    #[default]
    None,
    Select(Entity),
    Expand(Entity),
    Collapse(Entity),
    ToggleExpanded(Entity),
}

impl HierarchyAction {
    #[inline]
    pub fn is_some(&self) -> bool {
        *self != HierarchyAction::None
    }
    #[inline]
    pub fn is_none(&self) -> bool {
        *self == HierarchyAction::None
    }
    #[inline]
    pub fn get_entity_if_select_action(&self) -> Option<Entity> {
        match self {
            HierarchyAction::Select(entity) => Some(*entity),
            _ => None,
        }
    }
}

fn draw_hierarchy(
    ui: &mut Ui,
    hierarchy: &Hierarchy,
    active_entry: Option<Entity>,
) -> HierarchyAction {
    let row_height = egui::TextStyle::Body.resolve(ui.style()).size * 1.5;
    let table = TableBuilder::new(ui)
        .striped(true)
        .vscroll(true)
        .id_salt("hierarchy_table")
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(egui_extras::Column::remainder().at_least(100.0))
        .sense(egui::Sense::click());
    let mut response = HierarchyAction::None;
    table.body(|body| {
        body.rows(row_height, hierarchy.visible_entries.len(), |mut row| {
            let entity = hierarchy.visible_entries[row.index()];

            let is_active = active_entry.is_some_and(|e| e.eq(&entity));
            row.set_selected(is_active);
            row.col(|ui| {
                let new_response = draw_entry_single(ui, entity, hierarchy, is_active);
                if new_response.is_some() {
                    response = new_response;
                }
            });
            if response.is_some() {
                return;
            }

            if row.response().double_clicked() {
                response = HierarchyAction::ToggleExpanded(entity);
            } else if row.response().clicked() {
                response = HierarchyAction::Select(entity);
            }
        });
    });
    response
}
fn draw_entry_single(
    ui: &mut Ui,
    ent: Entity,
    hierarchy: &Hierarchy,
    is_active: bool,
) -> HierarchyAction {
    let depth = hierarchy.get_depth(ent, 0);
    let Some(entry) = hierarchy.entries.get(&ent) else {
        return HierarchyAction::None;
    };
    let mut color = if is_active {
        ui.style().visuals.strong_text_color()
    } else {
        ui.style().visuals.text_color()
    };
    if entry.is_disabled() {
        color = ui.style().visuals.disable(color);
    }
    let base_height = ui.available_height() / 1.5;

    let (id, rect) = ui.allocate_space(Vec2::new(base_height, base_height));

    if entry.has_childern() {
        let header_response = ui.interact(rect, id, Sense::click());
        let (mut icon_rect, _) = ui.spacing().icon_rectangles(rect);
        icon_rect.set_center(egui::pos2(
            header_response.rect.left() + ui.spacing().indent / 2.0,
            header_response.rect.center().y,
        ));
        let icon_response = header_response.clone().with_new_rect(icon_rect);
        egui::collapsing_header::paint_default_icon(
            ui,
            if entry.expanded { 1.0 } else { 0.0 },
            &icon_response,
        );
        // let first_atom = if entry.expanded { "V" } else { ">" };
        // if ui
        //     .add_sized(
        //         Vec2::new(base_height, base_height),
        //         egui::Button::new(first_atom)
        //             .stroke(Stroke {
        //                 width: 1.0,
        //                 color: egui::Color32::TRANSPARENT,
        //             })
        //             .fill(egui::Color32::from_black_alpha(0)),
        //     )
        //     .clicked()
        if icon_response.clicked() {
            return HierarchyAction::ToggleExpanded(entry.id);
        }
    }
    let depth = depth as f32;

    if depth > 0.1 {
        ui.add_space(base_height * depth);
    }
    // let widget_text: RichText = entry.name.as_str().into();
    // let base_height = ui.text_style_height(&egui::TextStyle::Body);
    // let widget_text: WidgetText = widget_text.line_height(Some(base_height * 1.3)).into();

    // let btn = egui::Button::new(widget_text)
    //     .stroke(Stroke {
    //         width: 1.0,
    //         color: egui::Color32::TRANSPARENT,
    //     })
    //     .fill(egui::Color32::from_black_alpha(0))
    //     .min_size(Vec2::new(100.0, 20.0));
    // ui.add(
    //     egui::Label::new(widget_text)
    //         .extend()
    //         .halign(egui::Align::Min)
    //         .truncate()
    //         .sense(Sense::hover())
    //         .show_tooltip_when_elided(true),
    // );
    ui.add(
        egui::Label::new(egui::text::LayoutJob::simple_singleline(
            entry.name.as_str().into(),
            egui::FontId::default(),
            color,
        ))
        .wrap_mode(egui::TextWrapMode::Truncate)
        .selectable(false)
        .sense(Sense::empty()),
    );
    HierarchyAction::None
    // });
    // if inner_response.inner.is_none() && inner_response.response.clicked() {
    //     if entry.filter_match == FilterMatch::Match {
    //         if is_active {
    //             return HierarchyAction::ToggleExpanded(entry.id);
    //         } else {
    //             return HierarchyAction::Select(entry.id);
    //         }
    //     }
    // }
    // inner_response.inner
    // let fill_clr = if is_active {
    //     ui.style().visuals.extreme_bg_color
    // } else {
    //     if darker {
    //         ui.style().visuals.faint_bg_color
    //     } else {
    //         egui::Color32::from_black_alpha(0)
    //     }
    // };
    // let frame_response = egui::Frame::new()
    //     .fill(fill_clr)
    //     .show(ui, |ui| {
    //         response = ui
    //             .horizontal(|ui| {
    //                 let depth = if entry.has_childern() {
    //                     let first_atom = if entry.expanded { "V" } else { ">" };
    //                     if ui
    //                         .add_sized(
    //                             Vec2::new(base_height, base_height),
    //                             egui::Button::new(first_atom)
    //                                 .stroke(Stroke {
    //                                     width: 1.0,
    //                                     color: egui::Color32::TRANSPARENT,
    //                                 })
    //                                 .fill(egui::Color32::from_black_alpha(0)),
    //                         )
    //                         .clicked()
    //                     {
    //                         return HierarchyAction::ToggleExpanded(entry.id);
    //                     }
    //                     depth as f32
    //                 } else {
    //                     depth as f32 * 2.0 + 1.0
    //                 };

    //                 if depth > 0.1 {
    //                     ui.add_space(base_height * depth);
    //                 }
    //                 let widget_text: RichText = entry.name.as_str().into();
    //                 let base_height = ui.text_style_height(&egui::TextStyle::Body);
    //                 let widget_text: WidgetText =
    //                     widget_text.line_height(Some(base_height * 1.3)).into();

    //                 // let btn = egui::Button::new(widget_text)
    //                 //     .stroke(Stroke {
    //                 //         width: 1.0,
    //                 //         color: egui::Color32::TRANSPARENT,
    //                 //     })
    //                 //     .fill(egui::Color32::from_black_alpha(0))
    //                 //     .min_size(Vec2::new(100.0, 20.0));
    //                 ui.add(
    //                     egui::Label::new(widget_text)
    //                         .extend()
    //                         .halign(egui::Align::Min)
    //                         .truncate()
    //                         .show_tooltip_when_elided(true),
    //                 );
    //                 if ui.interact_bg(sense)
    //                 HierarchyAction::None
    //             })
    //             .inner;
    //     })
    //     .response;
    // if frame_response.clicked() {
    //     if entry.filter_match == FilterMatch::Match {
    //         if is_active {
    //             return HierarchyAction::ToggleExpanded(entry.id);
    //         } else {
    //             return HierarchyAction::Select(entry.id);
    //         }
    //     }
    // }
    // response
}
