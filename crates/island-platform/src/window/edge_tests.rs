//! Compare an extra lower-edge reveal with the shipped hover on identical paths.
//! No desktop input or additional production hit area.
use super::{Duration, Instant, Spring, TabGuard, WindowBridgeState};
use island_core::quick::{Edge, EdgeHover, Hover};

#[derive(Clone, Copy)]
enum Path {
    Hold,
    Centre,
    Cross,
    DragWindow,
    Tab(f32),
}

#[derive(Default, Debug)]
struct Results {
    holds: usize,
    crosses: usize,
    drags: usize,
    tab_opens: usize,
    tab_hits: usize,
}

fn replay(dpi: f32, hz: u32, notch: bool, playing: bool, path: Path, reveal: Option<f32>) -> (bool, bool) {
    let mut bridge = WindowBridgeState::new(dpi, 0, 0);
    bridge.hit_visible = true;
    let top = if notch { 0. } else { 4. };
    bridge.layout.top_y = top;
    bridge.layout.notch_blend = if notch { 1. } else { 0. };
    bridge.layout.corner_radius = if notch {
        10.
    } else if playing {
        14.
    } else {
        13.
    };
    let cx = bridge.layout.center_x;
    let w = match (playing, notch) {
        (true, true) => 212.,
        (true, false) => 194.,
        (false, true) => 138.,
        (false, false) => 126.,
    };
    let h = (if notch { 28. } else { 26. }) + if playing { 2. } else { 0. };
    let mut width = Spring::new(w, 340., 27.);
    let mut height = Spring::new(h, 340., 27.);
    let mut guard = TabGuard::new();
    let mut bar = Hover::default();
    let mut edges = EdgeHover::default();
    let mut previewed = false;
    let start = Instant::now();
    let mut edge_since = None;
    let mut hit = false;
    let dt = 1. / hz as f32;
    for frame in 0..=hz {
        let t = frame as f32 / hz as f32;
        let pixel = |n: f32| (n * dpi).round() / dpi;
        let bottom = top + h + 2.;
        let (x, y, down) = match path {
            Path::DragWindow => (cx, (top + 54. - t * 180.).max(bottom - 3.5), true),
            Path::Cross => (cx - 50. + 100. * t, bottom - 3.5, false),
            Path::Centre => (cx, top + h * 0.5, false),
            Path::Hold => (cx, bottom - 3.5, false),
            // Approach the browser tab from above, then stop just outside
            // the normal hovered boundary. Sample the hit before the press.
            Path::Tab(offset) => {
                let progress = ((t - 0.220) / 0.025).clamp(0., 1.);
                (cx, bottom - 3.5 + (3.5 + offset) * progress, false)
            }
        };
        let (x, y) = (pixel(x), pixel(y));
        bridge.layout.width = width.value;
        bridge.layout.height = height.value;
        let inside = bridge.contains_pixel(x, y);
        let dodge = guard.step(
            t,
            x,
            y,
            cx,
            width.value / 2.,
            inside,
            false,
            true,
            true,
            down,
            false,
        );
        let over = inside && !dodge;
        if matches!(path, Path::Tab(_)) && (0.250..0.280).contains(&t) {
            hit |= over;
        }
        let now = start + Duration::from_secs_f32(t);
        let peek = edges.update(now, &bridge.layout,
            (reveal.is_none() && over && !down).then_some([x, y]));
        if let Some(edge) = peek {
            assert!(t >= 0.2);
            assert!(matches!(path, Path::Hold | Path::Tab(_)));
            assert_eq!(edge, Edge::Hardware);
            previewed = true;
        }
        if bar.update(
            now,
            edges.target().is_none(),
            over.then_some([x, y]),
            down,
        ) {
            assert!(t >= 0.280);
            assert!(reveal.is_some() || matches!(path, Path::Centre));
            return (true, hit);
        }
        // Anchor the trigger strip to the normal (hovered) bottom. Moving
        // the strip with the reveal can retract it beneath a still cursor.
        if !over || down || y < bottom - 5. {
            edge_since = None;
        } else {
            edge_since.get_or_insert(t);
        }
        let extra = if edge_since.is_some_and(|since| t - since >= 0.140) {
            reveal.unwrap_or(0.)
        } else {
            0.
        };
        let target = if over { w + 10. } else { w };
        if width.target != target {
            let (k, d) = if over { (340., 27.) } else { (420., 34.) };
            width.set_preset(k, d);
            height.set_preset(k, d);
        }
        width.set_target(target);
        height.set_target(if over { h + 2. + extra } else { h });
        width.step(dt);
        height.step(dt);
    }
    if reveal.is_none() && matches!(path, Path::Tab(_)) {
        assert!(edges.target().is_none());
    }
    (previewed, hit)
}

#[test]
fn bottom_preview_leaves_tabs_and_centre_accessible() {
    for dpi in [1., 1.25, 1.5, 2.] {
        for hz in [60, 120, 144] {
            for notch in [false, true] {
                for playing in [false, true] {
                    let run = |path| replay(dpi, hz, notch, playing, path, None);
                    assert!(run(Path::Centre).0);
                    assert!(run(Path::Hold).0);
                    assert!(!run(Path::Cross).0);
                    assert!(!run(Path::DragWindow).0);
                    for offset in [0.5, 1., 1.5, 2., 2.5, 3.] {
                        assert!(!run(Path::Tab(offset)).1);
                    }
                }
            }
        }
    }
}

#[test]
fn compare_lower_edge_reveal_with_normal_hover() {
    for reveal in [0., 3., 4., 5.] {
        let mut results = Results::default();
        for dpi in [1., 1.25, 1.5, 2.] {
            for hz in [60, 120, 144] {
                for notch in [false, true] {
                    for playing in [false, true] {
                        let run = |path| replay(dpi, hz, notch, playing, path, Some(reveal));
                        results.holds += run(Path::Hold).0 as usize;
                        results.crosses += run(Path::Cross).0 as usize;
                        results.drags += run(Path::DragWindow).0 as usize;
                        for offset in [0.5, 1., 1.5, 2., 2.5, 3.] {
                            let (opened, hit) = run(Path::Tab(offset));
                            results.tab_opens += opened as usize;
                            results.tab_hits += hit as usize;
                        }
                    }
                }
            }
        }
        eprintln!("extra {reveal} DIP {results:?}");
        assert_eq!((results.holds, results.crosses, results.drags), (48, 0, 0));
        if reveal == 0. {
            assert_eq!((results.tab_hits, results.tab_opens), (0, 0));
        } else {
            assert!(results.tab_hits > 0 && results.tab_opens > 0);
        }
    }
}
