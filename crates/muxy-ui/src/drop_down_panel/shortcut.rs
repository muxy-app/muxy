use super::keys::{KeyCombo, canonical_key};

#[derive(Clone, Debug, Eq, PartialEq)]
pub enum DropDownPanelShortcut {
    Unassigned,
    KeyCombo {
        key_combo: KeyCombo,
        virtual_key_code: u16,
    },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct RegistrationIdentity {
    pub modifiers: u64,
    pub virtual_key_code: u16,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ConflictCandidate {
    pub label: String,
    pub combo: KeyCombo,
}

impl DropDownPanelShortcut {
    pub(super) fn canonicalized(
        &self,
        mut key_resolver: impl FnMut(u16) -> Option<String>,
    ) -> Option<Self> {
        match self {
            Self::Unassigned => Some(Self::Unassigned),
            Self::KeyCombo {
                virtual_key_code, ..
            } => {
                let identity = self.registration_identity()?;
                let key = canonical_key(&key_resolver(*virtual_key_code)?);
                let key_combo = KeyCombo::new(&key, identity.modifiers);
                key_combo.is_supported_shortcut().then_some(Self::KeyCombo {
                    key_combo,
                    virtual_key_code: *virtual_key_code,
                })
            }
        }
    }

    pub(super) fn registration_identity(&self) -> Option<RegistrationIdentity> {
        let Self::KeyCombo {
            key_combo,
            virtual_key_code,
        } = self
        else {
            return None;
        };
        (key_combo.is_supported_shortcut() && *virtual_key_code <= 127).then_some(
            RegistrationIdentity {
                modifiers: key_combo.modifiers,
                virtual_key_code: *virtual_key_code,
            },
        )
    }

    pub fn key_combo(&self) -> Option<&KeyCombo> {
        match self {
            Self::KeyCombo { key_combo, .. } => Some(key_combo),
            Self::Unassigned => None,
        }
    }
}
