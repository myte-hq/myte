use myte_core::campaign::Campaign;
use ratatui::prelude::*;

pub fn derive_status_lines<'a>(campaign: &'a Campaign) -> Text<'a> {
    let mut first_line = Vec::new();

    first_line.push(Span::from(campaign.meta.title.to_string()).fg(Color::Blue));

    Text::from(vec![Line::from(first_line)])
}
