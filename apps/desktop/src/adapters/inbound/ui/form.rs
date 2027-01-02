use gpui_kit::{
    component::{
        ActiveTheme, Disableable, IndexPath, Sizable,
        button::Button,
        input::{InputEvent, Textarea, TextareaState},
        label::Label,
        scroll::ScrollableElement,
        select::{SearchableVec, Select, SelectEvent, SelectItem, SelectState},
    },
    prelude::FluentBuilder,
    *,
};
use uuid::Uuid;

use crate::core::{
    edit::{EditError, EditField, EditFields as Fields},
    graph::{
        CardKind, ContextPattern, DddRelation, DomainKind, Graph, Node, ProjectMode, card_label,
    },
};

use super::{Editor, Selection};

pub(super) struct Form {
    pub selection: Selection,
    name: Entity<TextareaState>,
    kind: Option<Entity<TextareaState>>,
    card_kind: Option<Entity<ChoiceSelect<Option<CardKind>>>>,
    membership: Option<Entity<ChoiceSelect<Option<Uuid>>>>,
    domain: Option<Entity<ChoiceSelect<Option<DomainKind>>>>,
    pattern: Option<Entity<ChoiceSelect<ContextPattern>>>,
    description: Entity<TextareaState>,
    reference: Entity<TextareaState>,
    ends: Option<[Entity<ChoiceSelect<Uuid>>; 2]>,
    relation: Option<DddRelation>,
    suggested_name: Option<&'static str>,
    original: Option<Fields>,
    validation: Option<(EditField, String)>,
    scroll: ScrollHandle,
    validation_anchor: ScrollAnchor,
    _subscriptions: Vec<Subscription>,
}

type ChoiceSelect<T> = SelectState<SearchableVec<Choice<T>>>;

#[derive(Clone)]
struct Choice<T> {
    id: SharedString,
    value: T,
    title: SharedString,
}

impl<T: Clone + PartialEq + 'static> SelectItem for Choice<T> {
    type Value = T;

    fn title(&self) -> SharedString {
        self.title.clone()
    }

    fn value(&self) -> &T {
        &self.value
    }

    fn render(&self, _: &mut Window, _: &mut App) -> impl IntoElement {
        div()
            .id(self.id.clone())
            .test_support()
            .truncate()
            .child(self.title.clone())
    }

    fn display_title(&self) -> Option<AnyElement> {
        Some(
            div()
                .truncate()
                .child(self.title.clone())
                .into_any_element(),
        )
    }
}

impl Form {
    pub fn new(
        selection: Selection,
        graph: &Graph,
        initial_ends: [Option<Uuid>; 2],
        window: &mut Window,
        cx: &mut Context<Editor>,
    ) -> Self {
        let original = Fields::from_graph(selection, graph);
        let empty = Fields::default();
        let values = original.as_ref().unwrap_or(&empty);
        let name = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(1)
                .default_value(values.name.clone())
        });
        let kind = matches!(selection, Selection::Node(_)).then(|| {
            cx.new(|cx| {
                TextareaState::new(window, cx)
                    .rows(1)
                    .default_value(values.kind.clone().unwrap_or_default())
            })
        });
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(3)
                .default_value(values.description.clone().unwrap_or_default())
        });
        let reference = cx.new(|cx| {
            TextareaState::new(window, cx)
                .rows(2)
                .default_value(values.reference.clone().unwrap_or_default())
        });
        let mut subscriptions = vec![
            cx.subscribe(&name, |editor, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    clear_validation(editor, EditField::Name, cx);
                }
            }),
            cx.subscribe(&description, input_changed),
            cx.subscribe(&reference, input_changed),
        ];
        if let Some(kind) = &kind {
            subscriptions.push(cx.subscribe(kind, input_changed));
        }
        let card_kind = (kind.is_some() && graph.mode() == ProjectMode::Ddd).then(|| {
            let choices: Vec<_> = CardKind::ALL
                .into_iter()
                .map(Some)
                .chain(original.is_some().then_some(None))
                .map(|kind| Choice {
                    id: kind.map_or("unclassified", CardKind::key).into(),
                    value: kind,
                    title: card_label(kind).into(),
                })
                .collect();
            let index = original.as_ref().and_then(|fields| {
                choices
                    .iter()
                    .position(|choice| choice.value == fields.card_kind)
            });
            let select = cx.new(|cx| {
                SelectState::new(
                    SearchableVec::new(choices),
                    index.map(IndexPath::new),
                    window,
                    cx,
                )
            });
            subscriptions.push(cx.subscribe(&select, |editor, _, _: &SelectEvent<_>, cx| {
                clear_validation(editor, EditField::CardKind, cx);
            }));
            select
        });

        let context_choices = || {
            let mut choices: Vec<_> = graph
                .context_map()
                .contexts
                .values()
                .map(|context| {
                    let short_id = context.id.simple().to_string();
                    let name = format!("{}  #{}", context.name, &short_id[..8]);
                    Choice {
                        id: context.id.to_string().into(),
                        value: context.id,
                        title: name.into(),
                    }
                })
                .collect();
            choices.sort_by(|a, b| a.title.cmp(&b.title));
            choices
        };
        let membership =
            (kind.is_some() && graph.mode() == ProjectMode::Ddd && !graph.context_map().is_empty())
                .then(|| {
                    let choices = std::iter::once(choice(None, "未所属"))
                        .chain(context_choices().into_iter().map(|item| Choice {
                            id: item.id,
                            value: Some(item.value),
                            title: item.title,
                        }))
                        .collect();
                    choice_select(
                        choices,
                        Some(values.membership),
                        true,
                        Some(EditField::Membership),
                        &mut subscriptions,
                        window,
                        cx,
                    )
                });
        let domain = matches!(selection, Selection::Context(_)).then(|| {
            let choices = std::iter::once(choice(None, "未分類"))
                .chain(DomainKind::ALL.map(|kind| choice(Some(kind), kind.label())))
                .collect();
            choice_select(
                choices,
                Some(values.domain),
                false,
                None,
                &mut subscriptions,
                window,
                cx,
            )
        });
        let pattern = matches!(selection, Selection::ContextRelation(_)).then(|| {
            let choices = ContextPattern::ALL
                .map(|pattern| choice(pattern, pattern.label()))
                .into();
            choice_select(
                choices,
                Some(values.pattern),
                false,
                None,
                &mut subscriptions,
                window,
                cx,
            )
        });
        let ends = match selection {
            Selection::Edge(_) => {
                let mut choices: Vec<_> = graph
                    .nodes()
                    .values()
                    .map(|node| Choice {
                        id: node.id.to_string().into(),
                        value: node.id,
                        title: node_choice(node, graph.mode()).into(),
                    })
                    .collect();
                choices.sort_by(|a, b| a.title.cmp(&b.title));
                Some(choices)
            }
            Selection::ContextRelation(_) => Some(context_choices()),
            _ => None,
        }
        .map(|choices| {
            let [source, target] = values.ends;
            [
                (source.or(initial_ends[0]), EditField::Source),
                (target.or(initial_ends[1]), EditField::Target),
            ]
            .map(|(id, field)| {
                choice_select(
                    choices.clone(),
                    id,
                    true,
                    Some(field),
                    &mut subscriptions,
                    window,
                    cx,
                )
            })
        });
        let scroll = ScrollHandle::new();
        let validation_anchor = ScrollAnchor::for_handle(scroll.clone());
        Self {
            selection,
            name,
            kind,
            card_kind,
            membership,
            domain,
            pattern,
            description,
            reference,
            ends,
            relation: values.relation,
            suggested_name: None,
            original,
            validation: None,
            scroll,
            validation_anchor,
            _subscriptions: subscriptions,
        }
    }

    pub fn focus(&self, window: &mut Window, cx: &mut App) {
        self.name.update(cx, |input, cx| input.focus(window, cx));
    }

    fn fields(&self, cx: &App) -> Fields {
        Fields {
            name: self.name.read(cx).value().to_string(),
            kind: self
                .kind
                .as_ref()
                .and_then(|input| optional(input.read(cx).value())),
            card_kind: self.selected_card_kind(cx),
            membership: match &self.membership {
                Some(select) => select.read(cx).selected_value().copied().flatten(),
                None => self.original.as_ref().and_then(|fields| fields.membership),
            },
            domain: self
                .domain
                .as_ref()
                .and_then(|select| select.read(cx).selected_value().copied().flatten()),
            pattern: self
                .pattern
                .as_ref()
                .and_then(|select| select.read(cx).selected_value().copied())
                .unwrap_or_default(),
            description: optional(self.description.read(cx).value()),
            reference: optional(self.reference.read(cx).value()),
            ends: self.selected_ends(cx),
            relation: self.relation,
        }
    }

    fn selected_card_kind(&self, cx: &App) -> Option<CardKind> {
        match &self.card_kind {
            Some(select) => select.read(cx).selected_value().copied().flatten(),
            None => self.original.as_ref().and_then(|fields| fields.card_kind),
        }
    }

    fn selected_ends(&self, cx: &App) -> [Option<Uuid>; 2] {
        self.ends.as_ref().map_or([None; 2], |[source, target]| {
            [
                source.read(cx).selected_value().copied(),
                target.read(cx).selected_value().copied(),
            ]
        })
    }

    fn set_relation(&mut self, relation: Option<DddRelation>, window: &mut Window, cx: &mut App) {
        let name = self.name.read(cx).value();
        let next_name = relation.map(DddRelation::label);
        if name.trim().is_empty() || Some(name.as_str()) == self.suggested_name {
            self.name.update(cx, |input, cx| {
                input.set_value(next_name.unwrap_or_default(), window, cx);
            });
            self.suggested_name = next_name;
        } else {
            self.suggested_name = None;
        }
        self.relation = relation;
    }

    pub fn dirty(&self, cx: &App) -> bool {
        self.original
            .as_ref()
            .is_none_or(|original| *original != self.fields(cx))
    }

    pub fn exists(&self) -> bool {
        self.original.is_some()
    }

    pub fn apply(
        &mut self,
        graph: &mut Graph,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<(), EditError> {
        let (next_graph, fields) =
            self.fields(cx)
                .apply(self.selection, std::mem::take(graph), !self.exists());
        *graph = next_graph;
        let fields = fields?;
        if self.name.read(cx).value().as_str() != fields.name {
            self.name.update(cx, |input, cx| {
                input.set_value(fields.name.clone(), window, cx)
            });
        }
        self.original = Some(fields);
        self.validation = None;
        Ok(())
    }

    pub fn show_validation(&mut self, error: &EditError, window: &mut Window, cx: &mut App) {
        let focus = match error.field {
            EditField::Name => Some(self.name.focus_handle(cx)),
            EditField::CardKind => self
                .card_kind
                .as_ref()
                .map(|select| select.focus_handle(cx)),
            EditField::Membership => self
                .membership
                .as_ref()
                .map(|select| select.focus_handle(cx)),
            EditField::Source => self
                .ends
                .as_ref()
                .map(|[source, _]| source.focus_handle(cx)),
            EditField::Target => self
                .ends
                .as_ref()
                .map(|[_, target]| target.focus_handle(cx)),
        };
        let message = if error.field == EditField::Name {
            "名前を入力してください".to_owned()
        } else {
            error.to_string()
        };
        self.validation = Some((error.field, message));
        if let Some(focus) = focus {
            focus.focus(window, cx);
            // The anchor is positioned when the error field is next laid out.
            let anchor = self.validation_anchor.clone();
            window.on_next_frame(move |window, cx| anchor.scroll_to(window, cx));
        }
    }

    fn field_with_validation(
        &self,
        edit_field: EditField,
        label: &'static str,
        input: impl IntoElement,
        cx: &App,
    ) -> impl IntoElement {
        field(label, input, cx).when_some(
            self.validation
                .as_ref()
                .filter(|(current, _)| *current == edit_field),
            |field, (_, message)| {
                field
                    .anchor_scroll(Some(self.validation_anchor.clone()))
                    .child(
                        div()
                            .id("field-error")
                            .test_support()
                            .role(Role::Alert)
                            .aria_label(message.clone())
                            .text_xs()
                            .text_color(cx.theme().danger)
                            .child(message.clone()),
                    )
            },
        )
    }

    pub fn scroll_container(
        &self,
        graph: &Graph,
        disabled: bool,
        cx: &Context<Editor>,
    ) -> impl IntoElement {
        div()
            .id("inspector-form")
            .min_h_0()
            .flex_1()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .child(self.render(graph, disabled, cx))
            .vertical_scrollbar(&self.scroll)
    }

    fn render(&self, graph: &Graph, disabled: bool, cx: &Context<Editor>) -> impl IntoElement {
        let context_relation = self.pattern.is_some();
        let ddd = graph.mode() == ProjectMode::Ddd;
        let name_label = match self.selection {
            Selection::Node(_) if ddd => "カード名",
            Selection::Node(_) => "ノード名",
            Selection::Context(_) => "コンテキスト名",
            _ => "関係名",
        };
        let description_label = if self.ends.is_some() {
            "補足"
        } else {
            "説明"
        };
        let mut form = div().flex().flex_col().gap_3();
        if let Some(kind) = &self.card_kind {
            form = form.child(
                self.field_with_validation(
                    EditField::CardKind,
                    "カード種別",
                    Select::new(kind)
                        .id("card-kind")
                        .w_full()
                        .placeholder("種別を選択")
                        .accessibility_label("カード種別")
                        .disabled(disabled),
                    cx,
                ),
            );
        } else if let Some(kind) = self.selected_card_kind(cx) {
            form = form.child(field("カード種別", Label::new(kind.label()).text_sm(), cx));
        }
        form = form.child(
            self.field_with_validation(
                EditField::Name,
                name_label,
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .child(
                        Textarea::new(&self.name)
                            .w_full()
                            .disabled(disabled)
                            .aria_label(name_label),
                    )
                    .children(self.selected_card_kind(cx).filter(|_| ddd).map(|kind| {
                        Label::new(format!("例　{}", kind.name_example()))
                            .text_xs()
                            .text_color(cx.theme().muted_foreground)
                    })),
                cx,
            ),
        );
        if let Some(kind) = &self.kind
            && (!ddd || self.exists())
        {
            let label = if ddd {
                "自由記述の種別"
            } else {
                "種別"
            };
            form = form.child(field(
                label,
                Textarea::new(kind)
                    .w_full()
                    .disabled(disabled)
                    .aria_label(label),
                cx,
            ));
        }
        if let Some(select) = &self.membership {
            form = form.child(
                self.field_with_validation(
                    EditField::Membership,
                    "所属コンテキスト",
                    Select::new(select)
                        .id("context-membership")
                        .w_full()
                        .search_placeholder("コンテキストを検索")
                        .accessibility_label("所属コンテキスト")
                        .disabled(disabled),
                    cx,
                ),
            );
        }
        if let Some(select) = &self.domain {
            form = form.child(field(
                "ドメイン分類",
                Select::new(select)
                    .id("context-domain")
                    .w_full()
                    .accessibility_label("ドメイン分類")
                    .disabled(disabled),
                cx,
            ));
        }
        if let Some(select) = &self.pattern {
            form = form.child(field(
                "関係パターン",
                Select::new(select)
                    .id("context-pattern")
                    .w_full()
                    .accessibility_label("関係パターン")
                    .disabled(disabled),
                cx,
            ));
        }
        if let Some([source, target]) = &self.ends {
            let pattern = self
                .pattern
                .as_ref()
                .and_then(|select| select.read(cx).selected_value())
                .copied();
            let directional =
                pattern.is_some_and(|p| !p.is_symmetric() && p != ContextPattern::Unspecified);
            let labels = if directional {
                ["始点（上流）", "終点（下流）"]
            } else {
                ["始点", "終点"]
            };
            let entity_name = if context_relation {
                "コンテキスト"
            } else {
                "ノード"
            };
            for (label, (select, edit_field)) in labels
                .into_iter()
                .zip([(source, EditField::Source), (target, EditField::Target)])
            {
                form = form.child(
                    self.field_with_validation(
                        edit_field,
                        label,
                        Select::new(select)
                            .id(label)
                            .w_full()
                            .placeholder(format!("{entity_name}を選択"))
                            .search_placeholder(format!("{entity_name}を検索"))
                            .accessibility_label(label)
                            .disabled(disabled),
                        cx,
                    ),
                );
            }
            if !context_relation && (ddd || self.relation.is_some()) {
                form = form.child(self.relation_field(graph, disabled, cx));
            }
        }
        form.child(field(
            description_label,
            Textarea::new(&self.description)
                .w_full()
                .disabled(disabled)
                .aria_label(description_label),
            cx,
        ))
        .child(field(
            "出典",
            Textarea::new(&self.reference)
                .w_full()
                .disabled(disabled)
                .aria_label("出典"),
            cx,
        ))
    }

    fn relation_field(
        &self,
        graph: &Graph,
        disabled: bool,
        cx: &Context<Editor>,
    ) -> impl IntoElement {
        let [source, target] = self.selected_ends(cx);
        let eligible = source
            .zip(target)
            .and_then(|(source, target)| graph.relation_for(source, target));
        let mut choices = div().flex().flex_col().items_start().gap_1();
        if let Some(relation) = self.relation {
            choices = choices.child(Label::new(relation.label()).text_sm());
            if eligible != Some(relation) {
                choices = choices.child(
                    Label::new("この種別に合う端点を選んでください。")
                        .text_xs()
                        .text_color(cx.theme().danger),
                );
            }
        } else {
            choices = choices.child(Label::new("自由記述").text_sm());
        }
        if let Some(relation) = eligible.filter(|candidate| {
            graph.mode() == ProjectMode::Ddd && Some(*candidate) != self.relation
        }) {
            choices = choices.child(relation_button(
                "defined-relation",
                relation.label(),
                Some(relation),
                disabled,
                cx,
            ));
        }
        if self.relation.is_some() {
            choices = choices.child(relation_button(
                "free-relation",
                "自由記述に変更",
                None,
                disabled,
                cx,
            ));
        }
        field("関係種別", choices, cx)
    }
}

fn choice<T>(value: T, title: impl Into<SharedString>) -> Choice<T> {
    let title = title.into();
    Choice {
        id: title.clone(),
        value,
        title,
    }
}

fn choice_select<T: Clone + PartialEq + 'static>(
    choices: Vec<Choice<T>>,
    value: Option<T>,
    searchable: bool,
    field: Option<EditField>,
    subscriptions: &mut Vec<Subscription>,
    window: &mut Window,
    cx: &mut Context<Editor>,
) -> Entity<ChoiceSelect<T>> {
    let index = choices
        .iter()
        .position(|item| Some(&item.value) == value.as_ref());
    let select = cx.new(|cx| {
        SelectState::new(
            SearchableVec::new(choices),
            index.map(IndexPath::new),
            window,
            cx,
        )
        .searchable(searchable)
    });
    subscriptions.push(
        cx.subscribe(&select, move |editor, _, _: &SelectEvent<_>, cx| {
            if let Some(field) = field {
                clear_validation(editor, field, cx);
            } else {
                cx.notify();
            }
        }),
    );
    select
}

fn relation_button(
    id: &'static str,
    label: &'static str,
    relation: Option<DddRelation>,
    disabled: bool,
    cx: &Context<Editor>,
) -> Button {
    Button::new(id)
        .label(label)
        .small()
        .outline()
        .disabled(disabled)
        .on_click(cx.listener(move |editor, _, window, cx| {
            if !editor.busy
                && let Some(form) = &mut editor.form
            {
                form.set_relation(relation, window, cx);
                editor.error = None;
                clear_validation(editor, EditField::Target, cx);
            }
        }))
}

fn field(label: &'static str, input: impl IntoElement, cx: &App) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("field-{label}")))
        .flex()
        .flex_col()
        .gap_1()
        .child(
            Label::new(label)
                .text_sm()
                .text_color(cx.theme().muted_foreground),
        )
        .child(input)
}

fn clear_validation(editor: &mut Editor, changed: EditField, cx: &mut Context<Editor>) {
    if let Some(form) = &mut editor.form
        && form.validation.as_ref().is_some_and(|(field, _)| {
            *field == changed
                || matches!(
                    (*field, changed),
                    (EditField::Target, EditField::Source) | (EditField::Source, EditField::Target)
                )
        })
    {
        form.validation = None;
    }
    cx.notify();
}

fn input_changed<T: 'static>(
    _: &mut Editor,
    _: Entity<T>,
    event: &InputEvent,
    cx: &mut Context<Editor>,
) {
    if matches!(event, InputEvent::Change) {
        cx.notify();
    }
}

fn optional(value: SharedString) -> Option<String> {
    (!value.is_empty()).then(|| value.to_string())
}

fn node_choice(node: &Node, mode: ProjectMode) -> String {
    let mut title = node.name.clone();
    if mode == ProjectMode::Ddd {
        title.push_str(&format!(" · {}", card_label(node.event_storming_kind)));
    }
    if let Some(kind) = &node.kind {
        title.push_str(&format!(" · {kind}"));
    }
    if let Some(description) = &node.description {
        let summary: String = description
            .lines()
            .next()
            .unwrap_or_default()
            .chars()
            .take(30)
            .collect();
        if !summary.is_empty() {
            title.push_str(&format!(" · {summary}"));
        }
    }
    let short_id = node.id.simple().to_string();
    format!("{title}  #{}", &short_id[..8])
}
