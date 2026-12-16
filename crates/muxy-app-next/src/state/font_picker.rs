use muxy_ui_next::{Kit, Picker, PickerEvent, PickerFilter, PickerRow, PickerState, Text, tr};
use rune::{El, Family, Tx};

pub(crate) struct FontPicker<T> {
    slot: T,
    picker: PickerState,
}

impl<T: Copy + 'static> FontPicker<T> {
    pub(crate) fn new(slot: T, active: &str) -> Self {
        let rows = rune::text::installed_families()
            .iter()
            .map(|font| {
                let mut r = PickerRow::new(font.name(), font.name());
                r.current = font.name() == active;
                r
            })
            .collect();
        Self {
            slot,
            picker: PickerState::new(PickerFilter::Substring, rows),
        }
    }

    pub(crate) fn build<S: 'static>(
        &self,
        k: &Kit,
        access: impl Fn(&mut S) -> &mut Self + Copy + 'static,
        select: impl Fn(&mut S, T, String, &mut Tx) + Clone + 'static,
    ) -> El {
        Picker {
            key: "font-browser",
            name: &tr!("Search fonts…"),
            trailing: Some(Box::new(|k, r| {
                Some(
                    rune::text("AaBb 0123")
                        .font(Text::Body.style(k).family(Family::intern(&r.id)))
                        .color(k.c.text_base),
                )
            })),
            ..Default::default()
        }
        .build(
            k,
            &self.picker,
            move |s| &mut access(s).picker,
            move |s, event, tx| {
                let picker = access(s);
                if matches!(
                    event,
                    PickerEvent::Clicked | PickerEvent::Confirm | PickerEvent::SecondaryConfirm
                ) && let Some(row) = picker.picker.active()
                {
                    let choice = (picker.slot, row.id.clone());
                    select(s, choice.0, choice.1, tx);
                }
            },
        )
    }
}
