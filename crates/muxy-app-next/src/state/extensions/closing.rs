use super::{Effect, Effects, S, Value, json, runtime::evaluate};
use crate::state::{CloseRequest, TimerKey};
use muxy_app_core::PaneId;
use std::time::Duration;

pub(super) struct Pending {
    page: PaneId,
    id: u64,
    remaining: Vec<PaneId>,
    request: Option<CloseRequest>,
}

impl S {
    pub(in crate::state) fn ask_pages(
        &mut self,
        mut pages: Vec<PaneId>,
        request: Option<CloseRequest>,
        out: &mut Effects,
    ) {
        if self.host.closing.is_some() {
            return;
        }
        while let Some(page) = pages.pop() {
            let Some(descriptor) = self.extension_descriptor(page) else {
                continue;
            };
            if self.extensions.enabled(&descriptor.owner).is_none() {
                continue;
            }
            if !self.host.ready.contains(&page) {
                continue;
            }
            let surface = self.host.views.get(&page);
            let kind = surface.map_or("tab", |v| {
                if v.kind == "modal" {
                    "modalWebview"
                } else {
                    v.kind
                }
            });
            let key = surface.map_or_else(|| page.to_string(), |v| v.descriptor.kind.clone());
            let instance = surface.and_then(|v| v.instance.as_ref());
            let args = (json!(kind), json!(key), json!(instance));
            self.host.next += 1;
            let id = self.host.next;
            let js = format!(
                "globalThis.__muxyBeforeClose?.('{id}',{},{},{})",
                args.0, args.1, args.2
            );
            self.host.closing = Some(Pending {
                page,
                id,
                remaining: pages,
                request,
            });
            evaluate(page, js, out);
            out.push(Effect::Timer(
                TimerKey::PageClose(id),
                Some(Duration::from_millis(500)),
            ));
            return;
        }
        if let Some(request) = request {
            self.check_next(request, out);
        }
    }

    pub(super) fn page_answer(
        &mut self,
        page: Option<PaneId>,
        ack: bool,
        args: &Value,
        out: &mut Effects,
    ) -> Result<(), String> {
        let id = args["callID"]
            .as_str()
            .and_then(|v| v.parse::<u64>().ok())
            .ok_or("missing callID")?;
        if self
            .host
            .closing
            .as_ref()
            .is_none_or(|p| p.id != id || Some(p.page) != page)
        {
            return Err("close request expired".into());
        }
        if ack {
            out.push(Effect::Timer(
                TimerKey::PageClose(id),
                Some(Duration::from_secs(30)),
            ));
        } else {
            self.resolve_close(id, args["prevent"] == true, out);
        }
        Ok(())
    }

    pub(in crate::state) fn resolve_close(&mut self, id: u64, prevent: bool, out: &mut Effects) {
        if self.host.closing.as_ref().is_none_or(|p| p.id != id) {
            return;
        }
        let Some(pending) = self.host.closing.take() else {
            return;
        };
        out.push(Effect::Timer(TimerKey::PageClose(id), None));
        if prevent {
            return;
        }
        if pending.request.is_none() {
            self.close_surface(pending.page, Value::Null, out);
        } else {
            self.ask_pages(pending.remaining, pending.request, out);
        }
    }

    pub(in crate::state) fn request_surface_close(&mut self, page: PaneId, out: &mut Effects) {
        if self.host.ready.contains(&page) {
            self.ask_pages(vec![page], None, out);
        } else {
            self.close_surface(page, Value::Null, out);
        }
    }
}
