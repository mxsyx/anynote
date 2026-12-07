//! Private desktop image operations. A scope pins every read to a note revision.
use crate::document_session::DocumentId;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ImageScope {
    pub document: DocumentId,
    pub revision: Uuid,
    pub resource: Uuid,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields, rename_all = "snake_case")]
pub enum ImageCommand {
    BeginRead {
        scope: ImageScope,
        token: Uuid,
    },
    Read {
        token: Uuid,
        offset: u64,
        length: u32,
    },
    EndRead {
        token: Uuid,
    },
    Upload {
        document: DocumentId,
        resource: Uuid,
        name: String,
        offset: u64,
        bytes: Vec<u8>,
        complete: bool,
    },
    Release {
        document: DocumentId,
        resources: Vec<Uuid>,
    },
    Info {
        scope: ImageScope,
    },
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", deny_unknown_fields, rename_all = "snake_case")]
pub enum ImageReply {
    Chunk {
        bytes: Vec<u8>,
    },
    Uploaded {
        resource: Uuid,
    },
    Info {
        hash: String,
        length: u64,
        mime: String,
    },
    Ack,
}
