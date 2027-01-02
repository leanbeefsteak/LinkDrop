//! Tells screen readers what's in the window, because Windows can't see drawn buttons.

use crate::tv::{Control, HEIGHT, View, WIDTH};
use accesskit::{
    Action, ActionData, ActionHandler, ActionRequest, ActivationHandler, Live, Node, NodeId, Rect, Role, TreeId, TreeInfo,
    TreeUpdate,
};
use accesskit_windows::SubclassingAdapter;
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{Arc, Mutex},
};
use windows::Win32::{Foundation::HWND, UI::WindowsAndMessaging::IsWindowVisible};

const ROOT: NodeId = NodeId(100);

/// Something a screen reader asked for
pub enum Wish {
    Press(Control),
    Focus(Control),
    Set(Control, f32),
    Type(String),
}

pub struct Access {
    adapter: RefCell<Option<SubclassingAdapter>>,
    scale: Rc<Cell<f32>>,
    wishes: Arc<Mutex<Vec<ActionRequest>>>,
}

struct Activation(Rc<RefCell<View>>, Rc<Cell<f32>>);

impl ActivationHandler for Activation {
    fn request_initial_tree(&mut self) -> Option<TreeUpdate> {
        Some(tree(&*self.0.try_borrow().ok()?, self.1.get()))
    }
}

struct Actions(Arc<Mutex<Vec<ActionRequest>>>);

impl ActionHandler for Actions {
    fn do_action(&mut self, request: ActionRequest) {
        if let Ok(mut wishes) = self.0.lock() {
            wishes.push(request);
        }
    }
}

impl Access {
    pub fn new(hwnd: HWND, view: &Rc<RefCell<View>>) -> Self {
        let (scale, wishes) = (Rc::new(Cell::new(1.0)), Arc::default());
        // The adapter panics if the window is already showing.
        let adapter = (!unsafe { IsWindowVisible(hwnd) }.as_bool())
            .then(|| SubclassingAdapter::new(hwnd, Activation(view.clone(), scale.clone()), Actions(Arc::clone(&wishes))));
        Self { adapter: RefCell::new(adapter), scale, wishes }
    }

    pub fn set_scale(&self, scale: f32) {
        self.scale.set(scale);
    }

    pub fn update(&self, view: &RefCell<View>) {
        let events = match (self.adapter.try_borrow_mut(), view.try_borrow()) {
            (Ok(mut adapter), Ok(view)) => {
                adapter.as_mut().and_then(|a| a.update_if_active(|| tree(&view, self.scale.get())))
            }
            _ => None,
        };
        // Can call back into the window, so nothing is borrowed here.
        if let Some(events) = events {
            events.raise();
        }
    }

    pub fn wishes(&self) -> Vec<Wish> {
        let requests = self.wishes.lock().map(|mut w| std::mem::take(&mut *w)).unwrap_or_default();
        requests
            .into_iter()
            .filter_map(|r| {
                let control = *Control::ALL.get(r.target_node.0 as usize)?;
                match (r.action, r.data) {
                    (Action::Click, _) => Some(Wish::Press(control)),
                    (Action::Focus, _) => Some(Wish::Focus(control)),
                    (Action::SetValue, Some(ActionData::NumericValue(v))) => Some(Wish::Set(control, v as f32)),
                    (Action::SetValue, Some(ActionData::Value(text))) => Some(Wish::Type(text.into())),
                    _ => None,
                }
            })
            .collect()
    }
}

fn tree(view: &View, scale: f32) -> TreeUpdate {
    let mut nodes = Vec::new();
    let mut focus = ROOT;

    for (i, control) in Control::ALL.into_iter().enumerate() {
        // The power button is only for show.
        let role = match control {
            Control::Power => continue,
            Control::Screen => Role::Status,
            Control::Link => Role::TextInput,
            Control::Hold | Control::Bright => Role::Slider,
            Control::Glitch => Role::Switch,
            _ => Role::Button,
        };
        let id = NodeId(i as u64);
        let mut node = Node::new(role);
        let (area, s) = (control.area(), scale as f64);
        node.set_bounds(Rect::new(area.x as f64 * s, area.y as f64 * s, area.right() as f64 * s, area.bottom() as f64 * s));

        match control {
            Control::Screen => {
                node.set_label(
                    [view.state.headline()]
                        .into_iter()
                        .chain(view.state.detail().map(String::from))
                        .collect::<Vec<_>>()
                        .join("\n"),
                );
                node.set_live(Live::Polite);
            }
            Control::Link => {
                node.set_label("Link");
                node.set_value(view.link.as_str());
                node.add_action(Action::SetValue);
            }
            Control::Hold | Control::Bright => {
                let value = if control == Control::Hold { view.hold } else { view.bright };
                node.set_label(if control == Control::Hold { "V hold" } else { "Bright" });
                node.set_numeric_value(value as f64);
                node.set_min_numeric_value(-1.0);
                node.set_max_numeric_value(1.0);
                node.set_numeric_value_step(0.05);
                node.add_action(Action::SetValue);
            }
            Control::Glitch => {
                node.set_label("Screen glitches");
                node.set_toggled(view.glitching.into());
            }
            Control::Enter => node.set_label("Get this link"),
            Control::Folder => node.set_label("Show in folder"),
            _ => node.set_label(if view.state.busy { "Cancel" } else { "Paste link" }),
        }

        if control != Control::Screen {
            node.add_action(Action::Focus);
        }
        if matches!(control, Control::Glitch | Control::Enter | Control::Folder | Control::Paste) {
            node.add_action(Action::Click);
        }
        if !view.enabled(control) {
            node.set_disabled();
        }
        if view.focus == Some(control) {
            focus = id;
        }
        nodes.push((id, node));
    }

    let mut root = Node::new(Role::Window);
    root.set_label("Link Drop");
    root.set_bounds(Rect::new(0.0, 0.0, (WIDTH * scale) as f64, (HEIGHT * scale) as f64));
    root.set_children(nodes.iter().map(|(id, _)| *id).collect::<Vec<_>>());
    nodes.push((ROOT, root));
    TreeUpdate { nodes, tree: Some(TreeInfo::new(ROOT)), tree_id: TreeId::ROOT, focus }
}
