use muxy_ui_next::{
    Kit, Picker, PickerEvent, PickerFilter, PickerLayout, PickerRow, PickerState, tr,
};
use rune::{El, Tx};

pub(crate) struct FontPicker<T> {
    slot: T,
    picker: PickerState,
}

impl<T: Copy + 'static> FontPicker<T> {
    pub(crate) fn new(slot: T, active: &str) -> Self {
        let mut names: Vec<_> = rune::text::installed_families()
            .iter()
            .map(rune::text::InstalledFamily::name)
            .filter(|name| !name.starts_with('.'))
            .collect();
        names.sort_unstable_by_key(|name| name.to_lowercase());
        names.dedup();
        let rows = names
            .into_iter()
            .map(|name| {
                let mut row = PickerRow::new(name, name);
                row.current = name == active;
                row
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
            empty: Some(tr!("No fonts found")),
            name: &tr!("Search fonts…"),
            ..Default::default()
        }
        .build_with(
            PickerLayout {
                row_height: None,
                panel_height: None,
                compact: true,
                popover: true,
                checkmarks: true,
            },
            None,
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
