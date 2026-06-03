use myte_core::campaign::Campaign;
use ratatui::prelude::*;

pub fn derive_status_lines<'a>(campaign: &'a Campaign) -> Text<'a> {
    let mut first_line = Vec::new();

    let title_or_untitled = if campaign.title.is_empty() {
        "Untitled campaign"
    } else {
        campaign.title.as_str()
    };

    first_line.push(Span::from(title_or_untitled).fg(Color::Blue));

    Text::from(vec![Line::from(first_line)])
}
