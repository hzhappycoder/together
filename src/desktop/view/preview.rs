//! Measure the collapsed reader with the same font context and wrapping as Slint's Text.
use crate::desktop::{App, Desk};
use i_slint_core::{
    textlayout::sharedparley::parley::{
        LayoutContext, StyleProperty,
        style::{FontFamily, FontFamilyName, GenericFamily, OverflowWrap},
    },
    window::WindowInner,
};
use slint::ComponentHandle;
use std::cell::RefCell;

pub(in crate::desktop) fn bind(ui: &App) {
    let weak = ui.as_weak();
    let layouts = RefCell::new(LayoutContext::<[u8; 4]>::new());
    ui.global::<Desk>()
        .on_preview_height(move |text, width, size, family| {
            let Some(ui) = weak.upgrade() else { return 0. };
            let window = WindowInner::from_pub(ui.window());
            let scale = window.scale_factor();
            let mut fonts = window.context().font_context().borrow_mut();
            let mut layouts = layouts.borrow_mut();
            let families = [
                FontFamilyName::named(&family),
                FontFamilyName::Generic(GenericFamily::SansSerif),
                FontFamilyName::Generic(GenericFamily::SystemUi),
            ];
            let mut lines = 0;
            let mut height = 0_f32;
            // Slint lays out explicit paragraphs separately. A fallback font can make
            // any line taller, so use the actual third line's bottom, not a sample.
            for paragraph in text.split('\n') {
                if lines == 3 {
                    return (height / scale).ceil();
                }
                let mut builder = layouts.ranged_builder(&mut fonts, paragraph, scale, false);
                builder.push_default(StyleProperty::FontFamily(FontFamily::List(
                    (&families[usize::from(family.is_empty())..]).into(),
                )));
                builder.push_default(StyleProperty::FontSize(size));
                builder.push_default(StyleProperty::OverflowWrap(OverflowWrap::Anywhere));
                let mut layout = builder.build(paragraph);
                layout.break_all_lines(Some(width * scale));
                let top = height;
                for line in layout.lines() {
                    if lines == 3 {
                        return (height / scale).ceil();
                    }
                    height = top + line.metrics().max_coord;
                    lines += 1;
                }
            }
            0.
        });
}
