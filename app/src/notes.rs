//! Release notes are written in Markdown. This shows them as plain formatted text: headings and
//! **bold** become strong text, `names` lose their marks, and "- " lists become bullets.

use egui::{RichText, Ui};

pub fn show(ui: &mut Ui, text: &str) {
    for line in text.lines() {
        let t = line.trim_end();
        if t.is_empty() {
            ui.add_space(4.0);
            continue;
        }
        if let Some(h) = t.trim_start_matches('#').strip_prefix(' ').filter(|_| t.starts_with('#')) {
            ui.label(RichText::new(clean(h)).strong());
            continue;
        }
        let (bullet, body) = match t.trim_start().strip_prefix("- ").or_else(|| t.trim_start().strip_prefix("* ")) {
            Some(b) => (true, b),
            None => (false, t),
        };
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if bullet {
                ui.label("•  ");
            }
            for (i, part) in body.split("**").enumerate() {
                let part = clean(part);
                if !part.is_empty() {
                    ui.label(if i % 2 == 1 { RichText::new(part).strong() } else { RichText::new(part) });
                }
            }
        });
    }
}

fn clean(s: &str) -> String {
    s.replace('`', "")
}

#[cfg(test)]
mod tests {
    #[test]
    fn marks_are_removed() {
        assert_eq!(super::clean("`folio-1.0.0.msi`"), "folio-1.0.0.msi");
    }
}
