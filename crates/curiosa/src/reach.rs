//! Lets the keyboard reach buttons, because Iced's own only know the mouse: Tab goes to the next one, and
//! Enter or Space press it.

use iced::advanced::widget::operation::{Focusable, Operation, Outcome, Scrollable, focusable};
use iced::advanced::widget::{Id, Tree, Widget, operate, tree};
use iced::advanced::{Clipboard, Layout, Renderer as _, Shell, layout, mouse, overlay, renderer};
use iced::keyboard::{self, Key, key::Named};
use iced::{Border, Color, Event, Length, Rectangle, Size, Task, Theme, Vector, widget};

use crate::{Element, Message, SCROLL, look};

type Renderer = curiosa_video::Renderer;

/// A button that also works with the keyboard. Without a message, it can't be used now.
pub fn button<'a>(button: look::Button<'a>, press: Option<Message>) -> Element<'a> {
    let content = button.on_press_maybe(press.clone()).into();
    Element::new(Reachable { content, press })
}

/// Goes to the next button or field of the page, or the one before, and scrolls there.
pub fn go(back: bool) -> Task<Message> {
    let go =
        if back { operate(focusable::focus_previous()) } else { operate(focusable::focus_next()) };
    go.chain(reveal(None))
}

/// Scrolls to the container with this ID, or else to what has the focus.
pub fn reveal(target: Option<&'static str>) -> Task<Message> {
    let reveal = Reveal { target: target.map(Id::new), visible: None, distance: None };
    operate(reveal).then(|y| {
        widget::operation::scroll_by(SCROLL, widget::scrollable::AbsoluteOffset { x: 0.0, y })
    })
}

struct Reachable<'a> {
    content: Element<'a>,
    press: Option<Message>,
}

#[derive(Default)]
struct State {
    focused: bool,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focused
    }

    fn focus(&mut self) {
        self.focused = true;
    }

    fn unfocus(&mut self) {
        self.focused = false;
    }
}

impl Widget<Message, Theme, Renderer> for Reachable<'_> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State::default())
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.content)]
    }

    fn diff(&self, tree: &mut Tree) {
        tree.diff_children(std::slice::from_ref(&self.content));
    }

    fn size(&self) -> Size<Length> {
        self.content.as_widget().size()
    }

    fn layout(
        &mut self,
        tree: &mut Tree,
        renderer: &Renderer,
        limits: &layout::Limits,
    ) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &Renderer,
        operation: &mut dyn Operation,
    ) {
        if self.press.is_some() {
            operation.focusable(None, layout.bounds(), tree.state.downcast_mut::<State>());
        }
        let content = self.content.as_widget_mut();
        content.operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &Renderer,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(_)) if state.focused => {
                state.focused = false;
                shell.request_redraw();
            }
            Event::Keyboard(keyboard::Event::KeyPressed {
                key: Key::Named(Named::Enter | Named::Space),
                repeat: false,
                ..
            }) if state.focused => {
                if let Some(press) = &self.press {
                    shell.publish(press.clone());
                    shell.capture_event();
                    return;
                }
            }
            _ => {}
        }
        let content = self.content.as_widget_mut();
        content.update(
            &mut tree.children[0],
            event,
            layout,
            cursor,
            renderer,
            clipboard,
            shell,
            viewport,
        );
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &Renderer,
    ) -> mouse::Interaction {
        let content = self.content.as_widget();
        content.mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut Renderer,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        let content = self.content.as_widget();
        content.draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        if tree.state.downcast_ref::<State>().focused && self.press.is_some() {
            // Around the button, because many are only words.
            let quad = renderer::Quad {
                bounds: layout.bounds().expand(4),
                border: Border { color: theme.palette().text, width: 2.0, ..Border::default() },
                ..renderer::Quad::default()
            };
            renderer.fill_quad(quad, Color::TRANSPARENT);
        }
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &Renderer,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, Renderer>> {
        let content = self.content.as_widget_mut();
        content.overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

/// Finds out how far the page has to scroll to show something.
struct Reveal {
    /// Without one, it is what has the focus.
    target: Option<Id>,
    /// The visible part of the page, in the coordinates of its content.
    visible: Option<Rectangle>,
    distance: Option<f32>,
}

impl Reveal {
    fn found(&mut self, bounds: Rectangle) {
        /// So that one also sees what is around it.
        const AROUND: f32 = 40.0;
        let Some(visible) = self.visible else { return };
        let above = bounds.y - AROUND - visible.y;
        let below = bounds.y + bounds.height + AROUND - (visible.y + visible.height);
        self.distance =
            if above < 0.0 { Some(above) } else { (below > 0.0).then_some(below.min(above)) };
    }
}

impl Operation<f32> for Reveal {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<f32>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        id: Option<&Id>,
        bounds: Rectangle,
        _: Rectangle,
        translation: Vector,
        _: &mut dyn Scrollable,
    ) {
        if id == Some(&Id::new(SCROLL)) {
            self.visible = Some(bounds + translation);
        }
    }

    fn container(&mut self, id: Option<&Id>, bounds: Rectangle) {
        if id.is_some() && id == self.target.as_ref() {
            self.found(bounds);
        }
    }

    fn focusable(&mut self, _: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if self.target.is_none() && state.is_focused() {
            self.found(bounds);
        }
    }

    fn finish(&self) -> Outcome<f32> {
        self.distance.map_or(Outcome::None, Outcome::Some)
    }
}
