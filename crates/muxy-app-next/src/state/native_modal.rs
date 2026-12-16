use super::{Effect, Effects, Msg, TimerKey, Win, window::WindowUi};
use crate::desktop::{Desktop, dispatch};
use async_channel::Sender;
use muxy_app_core::modal::{
    ModalItem, ModalOptions, ModalQuery, ModalState, ModalToken, SearchOptions,
};
use muxy_ui_next::{
    Button, ButtonKind, ContentState, Icon, Kit, OverlayStack, Picker, PickerEvent, PickerFilter,
    PickerRow, PickerState, Size, tr,
};

pub(super) struct NativeModal {
    state: ModalState,
    result: Sender<Option<ModalItem>>,
    queries: Sender<ModalQuery>,
    options: SearchOptions,
    pending: Option<ModalQuery>,
}

impl Drop for NativeModal {
    fn drop(&mut self) {
        if let Some(answer) = self.state.complete(None) {
            let _ = self.result.try_send(answer);
        }
        self.result.close();
        self.queries.close();
    }
}

#[allow(dead_code, reason = "Extension host in P12b")]
impl WindowUi {
    pub(crate) fn open_native(
        &mut self,
        options: ModalOptions,
        result: Sender<Option<ModalItem>>,
        queries: Sender<ModalQuery>,
    ) -> ModalToken {
        let state = ModalState::new(options, vec![], true);
        let token = state.token();
        let modal = Box::new(NativeModal {
            state,
            result,
            queries,
            options: SearchOptions::default(),
            pending: None,
        });
        self.modal_picker = PickerState::new(PickerFilter::External, vec![]);
        modal.refresh(&mut self.modal_picker);
        self.native = Some(modal);
        token
    }

    pub(crate) fn feed_native(&mut self, token: ModalToken, items: Option<Vec<ModalItem>>) {
        if let Some(m) = self.native.as_mut()
            && match items {
                Some(rows) => m.state.feed(token, rows),
                None => m.state.finish(token),
            }
        {
            m.refresh(&mut self.modal_picker);
        }
    }

    pub(super) fn flush_query(&mut self) {
        if let Some(m) = self.native.as_mut()
            && let Some(query) = m.pending.take()
            && query.token == m.state.token()
        {
            let _ = m.queries.force_send(query);
        }
    }

    pub(super) fn modal_event(&mut self, win: Win, event: Option<PickerEvent>, out: &mut Effects) {
        use std::time::Duration;
        let Some(m) = self.native.as_mut() else {
            return;
        };
        let timer = TimerKey::Modal(win);
        match event {
            Some(PickerEvent::QueryChanged) => {
                if let Some(q) = m.state.set_query(self.modal_picker.query(), m.options) {
                    m.pending = Some(q);
                    out.push(Effect::Timer(timer, Some(Duration::from_millis(150))));
                }
                m.refresh(&mut self.modal_picker);
            }
            None | Some(PickerEvent::Confirm | PickerEvent::Clicked) => {
                if event.is_some() {
                    let Some(row) = self.modal_picker.active() else {
                        return;
                    };
                    let Some(answer) = m.state.complete(Some(&row.id)) else {
                        return;
                    };
                    let _ = m.result.try_send(answer);
                }
                self.native = None;
                self.modal_picker = PickerState::default();
                out.push(Effect::Timer(timer, None));
            }
            _ => {}
        }
    }

    pub(crate) fn native_dialog(&self, win: Win, k: &Kit, stack: &mut OverlayStack<Desktop>) {
        let Some(m) = &self.native else { return };
        let o = m.options;
        let name = &m.state.options.placeholder;
        let mut footer = rune::row().w_full().justify_end();
        if m.state.loading() && self.modal_picker.status.is_none() {
            footer.push_child(muxy_ui_next::Text::Body.truncated(k, tr!("Loading…")));
        }
        if m.state.options.search_toolbar {
            let mut case = o;
            case.case_sensitive ^= true;
            let mut word = o;
            word.whole_word ^= true;
            let mut regex = o;
            regex.regex ^= true;
            for (label, on, next) in [
                (tr!("Case"), o.case_sensitive, case),
                (tr!("Whole word"), o.whole_word, word),
                (tr!("Regex"), o.regex, regex),
            ] {
                let label = format!("{}{label}", if on { "✓ " } else { "" });
                let button = Button::new(ButtonKind::Secondary, label)
                    .size(Size::Compact)
                    .build(k);
                footer.push_child(button.on_press(move |d: &mut Desktop, tx: &mut rune::Tx| {
                    if let Some(m) = &mut d.model.windows.entry(win).or_default().native {
                        m.options = next;
                        dispatch(d, Msg::Modal(win, Some(PickerEvent::QueryChanged)), tx);
                    }
                }));
            }
        }
        let body = Picker {
            key: "native-modal",
            name,
            footer: Some(footer),
            ..Default::default()
        }
        .build(
            k,
            &self.modal_picker,
            move |d: &mut Desktop| &mut d.model.windows.entry(win).or_default().modal_picker,
            move |d, event, tx| dispatch(d, Msg::Modal(win, Some(event)), tx),
        );
        stack.picker_dialog("native", name, body, move |d, tx| {
            dispatch(d, Msg::Modal(win, None), tx);
        });
    }
}

impl NativeModal {
    fn refresh(&self, picker: &mut PickerState) {
        let s = &self.state;
        let rows: Vec<_> = s
            .visible_items()
            .map(|item| PickerRow {
                detail: item.subtitle.clone(),
                ..PickerRow::new(&item.id, &item.title)
            })
            .collect();
        let empty = rows.is_empty();
        picker.set_rows(rows);
        if empty {
            let (kind, title) = if let Some(error) = s.search_error() {
                (ContentState::Error, error.into())
            } else if s.loading() {
                (ContentState::Loading, tr!("Loading…").into_owned())
            } else {
                let title = if s.query().is_empty() {
                    &s.options.empty_label
                } else {
                    &s.options.no_match_label
                };
                (ContentState::Empty(Icon::Search), title.clone())
            };
            picker.status = Some((kind, title, String::new()));
        }
    }
}
