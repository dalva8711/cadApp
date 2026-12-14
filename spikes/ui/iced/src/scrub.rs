//! Drag-to-scrub handle: wraps any content (the field label). Press inside and
//! drag horizontally to emit `on_scrub(dx)` messages. It is a widget, not a
//! mouse_area + subscription, so a press and its drags in the same event batch
//! are handled in order.
use iced::advanced::layout::{self, Layout};
use iced::advanced::renderer;
use iced::advanced::widget::{self, tree, Tree, Widget};
use iced::advanced::{Clipboard, Shell};
use iced::{mouse, Element, Event, Length, Point, Rectangle, Size};

pub struct Scrub<'a, Message> {
    content: Element<'a, Message>,
    on_scrub: Box<dyn Fn(f32) -> Message + 'a>,
    on_start: Message,
    on_end: Message,
}

#[derive(Default)]
struct State {
    pos: Option<Point>,
    last: Option<Point>,
}

pub fn scrub<'a, Message: Clone + 'a>(
    content: impl Into<Element<'a, Message>>,
    on_scrub: impl Fn(f32) -> Message + 'a,
    on_start: Message,
    on_end: Message,
) -> Scrub<'a, Message> {
    Scrub { content: content.into(), on_scrub: Box::new(on_scrub), on_start, on_end }
}

impl<'a, Message: Clone + 'a> Widget<Message, iced::Theme, iced::Renderer> for Scrub<'a, Message> {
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
    fn layout(&mut self, tree: &mut Tree, renderer: &iced::Renderer, limits: &layout::Limits) -> layout::Node {
        self.content.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }
    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut iced::Renderer,
        theme: &iced::Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.content.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport)
    }
    fn operate(
        &mut self,
        tree: &mut Tree,
        layout: Layout<'_>,
        renderer: &iced::Renderer,
        operation: &mut dyn widget::Operation,
    ) {
        self.content.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation)
    }
    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        _cursor: mouse::Cursor,
        _renderer: &iced::Renderer,
        _clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        _viewport: &Rectangle,
    ) {
        let st = tree.state.downcast_mut::<State>();
        match event {
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                st.pos = Some(*position);
                if let Some(last) = st.last {
                    st.last = Some(*position);
                    shell.publish((self.on_scrub)(position.x - last.x));
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                if let Some(p) = st.pos.filter(|p| layout.bounds().contains(*p)) {
                    st.last = Some(p);
                    shell.publish(self.on_start.clone());
                    shell.capture_event();
                }
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                if st.last.take().is_some() {
                    shell.publish(self.on_end.clone());
                    shell.capture_event();
                }
            }
            _ => {}
        }
    }
    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        _viewport: &Rectangle,
        _renderer: &iced::Renderer,
    ) -> mouse::Interaction {
        let st = tree.state.downcast_ref::<State>();
        if st.last.is_some() || cursor.is_over(layout.bounds()) {
            mouse::Interaction::ResizingHorizontally
        } else {
            mouse::Interaction::None
        }
    }
}

impl<'a, Message: Clone + 'a> From<Scrub<'a, Message>> for Element<'a, Message> {
    fn from(s: Scrub<'a, Message>) -> Self {
        Element::new(s)
    }
}
