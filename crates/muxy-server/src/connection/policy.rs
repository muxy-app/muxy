use muxy_protocol::{ClientKind, DeviceKind, ErrorCode, RequestBody};

use crate::ServerError;

pub(super) fn permit(device: Option<DeviceKind>, body: &RequestBody) -> Result<(), ServerError> {
    match body {
        RequestBody::Authenticate(_) | RequestBody::Pair(_) => Err(ServerError::new(
            ErrorCode::BadRequest,
            "authentication is only the first request of a network connection",
        )),
        RequestBody::IdentifyClient(ClientKind::Unrecognized(_)) => Err(ServerError::new(
            ErrorCode::Unsupported,
            "this server doesn't know the client kind",
        )),
        RequestBody::ReadRemoteAccess
        | RequestBody::WriteRemoteAccess(_)
        | RequestBody::StartPairing
        | RequestBody::StartPairingWithHosts(_)
        | RequestBody::CancelPairing
        | RequestBody::RevokeDevice(_)
        | RequestBody::SetPushNotifications(_)
        | RequestBody::ResetPush(_)
        | RequestBody::ShareImages => local_only(device),
        RequestBody::RegisterPush(_) | RequestBody::UnregisterPush => phone_only(device),
        RequestBody::StopServer
        | RequestBody::StopServerIfIdle
        | RequestBody::WriteServerSettings(_)
        | RequestBody::Exec(_)
        | RequestBody::CancelExec(_)
        | RequestBody::ReportWorktreeTabs { .. }
        | RequestBody::OpenTunnel(_)
        | RequestBody::TunnelRead(_)
        | RequestBody::TunnelWrite(_)
        | RequestBody::CloseTunnel(_)
        | RequestBody::IdentifyClient(ClientKind::Desktop | ClientKind::Tui | ClientKind::Cli) => {
            desktop_only(device)
        }
        RequestBody::IdentifyClient(ClientKind::Mobile)
        | RequestBody::CancelCreation(_)
        | RequestBody::ListSessions
        | RequestBody::ReadCatalog { .. }
        | RequestBody::MutateProject(_)
        | RequestBody::SetWorktreeHidden { .. }
        | RequestBody::ListProjectSessions { .. }
        | RequestBody::CreateSession { .. }
        | RequestBody::EndSession(_)
        | RequestBody::Attach { .. }
        | RequestBody::AttachWithoutResize(_)
        | RequestBody::Detach(_)
        | RequestBody::Resize { .. }
        | RequestBody::ClearScreen(_)
        | RequestBody::Ping
        | RequestBody::ReadSavedScreen(_)
        | RequestBody::DiscardSession(_)
        | RequestBody::HistoryPage { .. }
        | RequestBody::SavedHistoryPage { .. }
        | RequestBody::DeferImages
        | RequestBody::StreamImages
        | RequestBody::ImageFrames { .. }
        | RequestBody::Search { .. }
        | RequestBody::SetTerminalColors(_)
        | RequestBody::SetSessionColors { .. }
        | RequestBody::SetSessionName { .. }
        | RequestBody::WatchSessionMetadata
        | RequestBody::ReadServerSettings
        | RequestBody::SyncSessionReferences { .. }
        | RequestBody::CloseSession { .. }
        | RequestBody::MoveSession { .. }
        | RequestBody::Git(_)
        | RequestBody::ReadActivity
        | RequestBody::AcknowledgeActivity(_)
        | RequestBody::ClaimActivity(_)
        | RequestBody::Files(_)
        | RequestBody::ListFolders(_)
        | RequestBody::ListEntries(_)
        | RequestBody::Upload(_)
        | RequestBody::WriteInput { .. } => Ok(()),
    }
}

fn local_only(device: Option<DeviceKind>) -> Result<(), ServerError> {
    match device {
        None => Ok(()),
        Some(_) => Err(ServerError::new(
            ErrorCode::Unauthorized,
            "not available to paired devices",
        )),
    }
}

fn phone_only(device: Option<DeviceKind>) -> Result<(), ServerError> {
    match device {
        Some(DeviceKind::Phone) => Ok(()),
        None | Some(DeviceKind::Computer | DeviceKind::Unrecognized(_)) => Err(ServerError::new(
            ErrorCode::Unauthorized,
            "push notifications are only for paired phones",
        )),
    }
}

fn desktop_only(device: Option<DeviceKind>) -> Result<(), ServerError> {
    match device {
        None | Some(DeviceKind::Computer) => Ok(()),
        Some(DeviceKind::Phone | DeviceKind::Unrecognized(_)) => Err(ServerError::new(
            ErrorCode::Unauthorized,
            "not available to paired phones",
        )),
    }
}

#[cfg(test)]
mod tests {
    use muxy_protocol::{
        ClientKind, DeviceId, DeviceKind, PushEnvironment, PushPlatform, PushToken, RequestBody,
    };

    use super::permit;

    fn managing_access() -> [RequestBody; 5] {
        [
            RequestBody::ReadRemoteAccess,
            RequestBody::StartPairing,
            RequestBody::RevokeDevice(DeviceId::new()),
            RequestBody::SetPushNotifications(false),
            RequestBody::ResetPush(DeviceId::new()),
        ]
    }

    fn push_registration() -> [RequestBody; 2] {
        [
            RequestBody::RegisterPush(PushToken {
                platform: PushPlatform::Apns,
                token: "a".repeat(64),
                environment: Some(PushEnvironment::Production),
            }),
            RequestBody::UnregisterPush,
        ]
    }

    #[test]
    fn only_paired_phones_register_for_push_notifications() {
        for body in push_registration() {
            assert!(permit(Some(DeviceKind::Phone), &body).is_ok(), "{body:?}");
            for device in [
                None,
                Some(DeviceKind::Computer),
                Some(DeviceKind::Unrecognized(9)),
            ] {
                assert!(permit(device, &body).is_err(), "{device:?} {body:?}");
            }
        }
    }

    fn desktop_work() -> [RequestBody; 4] {
        [
            RequestBody::IdentifyClient(ClientKind::Desktop),
            RequestBody::CancelExec(1),
            RequestBody::StopServer,
            RequestBody::OpenTunnel(3000),
        ]
    }

    #[test]
    fn this_computer_may_ask_for_anything() {
        for body in managing_access().into_iter().chain(desktop_work()) {
            assert!(permit(None, &body).is_ok(), "{body:?}");
        }
    }

    #[test]
    fn a_paired_computer_works_like_a_desktop_but_cannot_manage_access() {
        let computer = Some(DeviceKind::Computer);
        for body in desktop_work() {
            assert!(permit(computer, &body).is_ok(), "{body:?}");
        }
        for body in managing_access() {
            assert!(permit(computer, &body).is_err(), "{body:?}");
        }
    }

    #[test]
    fn phones_and_unknown_devices_keep_a_phones_rights() {
        for kind in [DeviceKind::Phone, DeviceKind::Unrecognized(9)] {
            for body in managing_access().into_iter().chain(desktop_work()) {
                assert!(permit(Some(kind), &body).is_err(), "{kind:?} {body:?}");
            }
            assert!(permit(Some(kind), &RequestBody::ListSessions).is_ok());
            assert!(permit(Some(kind), &RequestBody::IdentifyClient(ClientKind::Mobile)).is_ok());
        }
    }
}
