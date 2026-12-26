use std::time::Duration;

use gpui::{Context, Task};

pub fn then<T: 'static, R: 'static>(
    cx: &Context<T>,
    future: impl Future<Output = R> + 'static,
    apply: impl FnOnce(&mut T, R, &mut Context<T>) + 'static,
) -> Task<()> {
    cx.spawn(async move |entity, cx| {
        let result = future.await;
        let _ = entity.update(cx, |this, cx| apply(this, result, cx));
    })
}

pub fn each<T: 'static, M: 'static>(
    cx: &Context<T>,
    receiver: async_channel::Receiver<M>,
    mut apply: impl FnMut(&mut T, M, &mut Context<T>) + 'static,
) -> Task<()> {
    cx.spawn(async move |entity, cx| {
        while let Ok(message) = receiver.recv().await {
            if entity
                .update(cx, |this, cx| apply(this, message, cx))
                .is_err()
            {
                break;
            }
        }
    })
}

pub fn after<T: 'static>(
    cx: &Context<T>,
    duration: Duration,
    apply: impl FnOnce(&mut T, &mut Context<T>) + 'static,
) -> Task<()> {
    let executor = cx.background_executor().clone();
    then(
        cx,
        async move { executor.timer(duration).await },
        move |this, (), cx| apply(this, cx),
    )
}

pub fn every<T: 'static>(
    cx: &Context<T>,
    interval: Duration,
    mut tick: impl FnMut(&mut T, &mut Context<T>) + 'static,
) -> Task<()> {
    cx.spawn(async move |entity, cx| {
        loop {
            cx.background_executor().timer(interval).await;
            if entity.update(cx, &mut tick).is_err() {
                break;
            }
        }
    })
}
