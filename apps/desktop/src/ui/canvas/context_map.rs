use super::*;

const CONTEXT_PADDING: f64 = 18.0;
const HEADER_HEIGHT: f64 = 25.0;
const EMPTY_WIDTH: f64 = 204.0;
const EMPTY_HEIGHT: f64 = 78.0;
const MIN_WIDTH: f64 = 140.0;
const MIN_HEIGHT: f64 = 58.0;
const HANDLE_SIZE: f64 = 12.0;
pub(super) const CONTEXT_COLOR: u32 = 0x389e93;

pub(super) fn context_bounds(graph: &Graph, viewport: &Viewport) -> BTreeMap<Uuid, Bounds<f64>> {
    let map = graph.context_map();
    if graph.mode() != ProjectMode::Ddd || map.is_empty() {
        return BTreeMap::new();
    }
    let mut boundaries = context_card_bounds(graph, viewport);
    let last_card = graph
        .positions()
        .values()
        .map(|position| position.y)
        .reduce(f64::max);
    let half = node_half_size(ProjectMode::Ddd);
    let empty_y = last_card.map_or(48.0, |y| (y + half.y + 52.0).max(48.0));
    let mut empty = 0;
    for id in map.contexts.keys() {
        let delta = match viewport.drag {
            Some(Drag::Context {
                id: moving, delta, ..
            }) if *id == moving => delta,
            _ => point(0.0, 0.0),
        };
        let position = map.positions.get(id);
        let manual_frame = match viewport.drag {
            Some(Drag::ResizeContext {
                id: resizing,
                preview,
                ..
            }) if *id == resizing => Some(preview),
            _ => position.and_then(|position| {
                let dimensions = position.size?;
                Some(Bounds::new(
                    point(position.x, position.y) + delta,
                    size(
                        dimensions.width.max(MIN_WIDTH),
                        dimensions.height.max(MIN_HEIGHT),
                    ),
                ))
            }),
        };
        boundaries
            .entry(*id)
            .and_modify(|cards| {
                if let Some(frame) = manual_frame {
                    *cards = enclosing_bounds(*cards, frame);
                }
            })
            .or_insert_with(|| {
                let origin = position.map_or_else(
                    || {
                        point(
                            16.0 + (empty % 3) as f64 * (EMPTY_WIDTH + 28.0),
                            empty_y + (empty / 3) as f64 * (EMPTY_HEIGHT + 36.0),
                        )
                    },
                    |position| point(position.x, position.y),
                );
                empty += 1;
                manual_frame
                    .unwrap_or_else(|| Bounds::new(origin + delta, size(EMPTY_WIDTH, EMPTY_HEIGHT)))
            });
    }
    boundaries
}

fn context_card_bounds(graph: &Graph, viewport: &Viewport) -> BTreeMap<Uuid, Bounds<f64>> {
    let mut boundaries = BTreeMap::new();
    let half = node_half_size(ProjectMode::Ddd);
    for (node_id, context_id) in &graph.context_map().memberships {
        let Some(position) = graph.positions().get(node_id) else {
            continue;
        };
        let center = viewport.position(graph, position);
        let top_left = center - half - point(CONTEXT_PADDING, CONTEXT_PADDING + HEADER_HEIGHT);
        let bottom_right = center + half + point(CONTEXT_PADDING, CONTEXT_PADDING);
        let card = Bounds::from_corners(top_left, bottom_right);
        boundaries
            .entry(*context_id)
            .and_modify(|bounds| *bounds = enclosing_bounds(*bounds, card))
            .or_insert(card);
    }
    boundaries
}

fn enclosing_bounds(first: Bounds<f64>, second: Bounds<f64>) -> Bounds<f64> {
    let a = first.bottom_right();
    let b = second.bottom_right();
    Bounds::from_corners(
        point(
            first.origin.x.min(second.origin.x),
            first.origin.y.min(second.origin.y),
        ),
        point(a.x.max(b.x), a.y.max(b.y)),
    )
}

pub(super) fn minimum_size(
    graph: &Graph,
    viewport: &Viewport,
    id: Uuid,
    origin: Coord,
) -> Size<f64> {
    let cards = context_card_bounds(graph, viewport)
        .get(&id)
        .map_or_else(|| point(0.0, 0.0), |bounds| bounds.bottom_right() - origin);
    size(MIN_WIDTH.max(cards.x), MIN_HEIGHT.max(cards.y))
}

pub(super) fn resize_handle(bounds: Bounds<f64>, transform: Transform) -> Bounds<f64> {
    let corner = transform.project(bounds.bottom_right());
    Bounds::new(
        corner - point(HANDLE_SIZE, HANDLE_SIZE),
        size(HANDLE_SIZE, HANDLE_SIZE),
    )
}

pub(super) fn center(bounds: Bounds<f64>) -> Coord {
    (bounds.origin + bounds.bottom_right()) / 2.0
}

pub(super) fn context_header(bounds: Bounds<f64>, transform: Transform) -> Bounds<f64> {
    Bounds::new(
        transform.project(bounds.origin),
        size(
            bounds.size.width * transform.scale,
            HEADER_HEIGHT * transform.scale,
        ),
    )
}

pub(super) fn context_edges(
    graph: &Graph,
    viewport: &Viewport,
    bounds: &BTreeMap<Uuid, Bounds<f64>>,
) -> Vec<CanvasEdge> {
    if bounds.is_empty() {
        return Vec::new();
    }
    let mut groups: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for relation in graph.context_map().relations.values() {
        let (a, b) = (relation.source_id, relation.target_id);
        groups
            .entry((a.min(b), a.max(b)))
            .or_default()
            .push(relation);
    }

    let mut edges = Vec::new();
    for ((first, second), group) in groups {
        let delta = center(bounds[&second]) - center(bounds[&first]);
        let length = delta.x.hypot(delta.y);
        let middle = (group.len() - 1) as f64 / 2.0;
        for (index, relation) in group.into_iter().enumerate() {
            let source = bounds[&relation.source_id];
            let target = bounds[&relation.target_id];
            let (start, end) = (center(source), center(target));
            let world = if source.intersects(&target) || length < 0.001 {
                let reach = 52.0 + index as f64 * 34.0;
                let a = point(start.x - 20.0, source.origin.y);
                let b = point(end.x + 20.0, target.origin.y);
                let top = a.y.min(b.y) - reach;
                [a, point(a.x - 45.0, top), point(b.x + 45.0, top), b]
            } else {
                let offset = point(-delta.y, delta.x) / length * ((index as f64 - middle) * 58.0);
                let a = node_boundary(
                    start,
                    start + (end - start) / 3.0 + offset,
                    point(source.size.width, source.size.height) / 2.0,
                );
                let b = node_boundary(
                    end,
                    end + (start - end) / 3.0 + offset,
                    point(target.size.width, target.size.height) / 2.0,
                );
                [a, a + (b - a) / 3.0 + offset, b + (a - b) / 3.0 + offset, b]
            };
            let screen = world.map(|p| viewport.transform.project(p));
            if screen
                .iter()
                .all(|p| p.x.abs() < 1_000_000.0 && p.y.abs() < 1_000_000.0)
            {
                let label = if relation.label == relation.pattern.label() {
                    relation.label.clone()
                } else {
                    format!("{} · {}", relation.label, relation.pattern.label())
                };
                edges.push(CanvasEdge {
                    item: Selection::ContextRelation(relation.id),
                    curve: Curve(screen),
                    label: caption(&label),
                    selected: false,
                    dashed: false,
                    arrow: !relation.pattern.is_symmetric(),
                });
            }
        }
    }
    edges
}

pub(super) struct CanvasContext {
    pub bounds: Bounds<f64>,
    pub title: SharedString,
    pub selected: bool,
}

pub(super) fn draw_boundary(
    context: &CanvasContext,
    transform: Transform,
    origin: Point<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let scale = transform.scale as f32;
    let start = transform.project(context.bounds.origin);
    let end = transform.project(context.bounds.bottom_right());
    if ![start.x, start.y, end.x, end.y]
        .into_iter()
        .all(|value| value.abs() < 1_000_000.0)
    {
        return;
    }
    let rect = Bounds::from_corners(origin + pixel(start), origin + pixel(end));
    let color: Hsla = if context.selected {
        cx.theme().primary
    } else {
        rgb(CONTEXT_COLOR).into()
    };
    window.paint_quad(quad(
        rect,
        px(10. * scale),
        color.opacity(0.08),
        px(if context.selected { 2. } else { 1. }),
        color,
        BorderStyle::Solid,
    ));
    let header = context_header(context.bounds, transform);
    let height = px(header.size.height as f32);
    if height >= px(10.) {
        let title = shape(
            &context.title,
            px((12. * scale).clamp(8.0, 23.0)),
            cx.theme().foreground,
            &window.text_style().font(),
            window,
        );
        paint_text(
            title,
            origin + pixel(center(header)),
            px(header.size.width as f32) - px(12.),
            height,
            window,
            cx,
        );
    }
}

pub(super) fn draw_resize_handle(
    context: &CanvasContext,
    transform: Transform,
    origin: Point<Pixels>,
    window: &mut Window,
    cx: &App,
) {
    let corner = transform.project(context.bounds.bottom_right());
    if !(corner.x.abs() < 1_000_000.0 && corner.y.abs() < 1_000_000.0) {
        return;
    }
    let handle = resize_handle(context.bounds, transform);
    let rect = Bounds::from_corners(
        origin + pixel(handle.origin),
        origin + pixel(handle.bottom_right()),
    );
    window.paint_quad(quad(
        rect,
        px(2.),
        cx.theme().primary,
        px(1.),
        cx.theme().background,
        BorderStyle::Solid,
    ));
}
