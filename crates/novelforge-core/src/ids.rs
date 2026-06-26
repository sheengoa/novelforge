use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

macro_rules! id_type {
    ($name:ident) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, JsonSchema)]
        #[serde(transparent)]
        pub struct $name(pub Uuid);

        impl $name {
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

id_type!(NovelId);
id_type!(ChapterId);
id_type!(SceneId);
id_type!(PlotLineId);
id_type!(CharacterId);
id_type!(JobId);
id_type!(EventId);
id_type!(CandidateArtifactId);
id_type!(CorrelationId);
id_type!(AggregateId);
id_type!(AuditVerdictId);
id_type!(ReaderDebtId);
id_type!(PayoffId);
