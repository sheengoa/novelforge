use axum::{
    extract::{
        ws::{Message, WebSocket, WebSocketUpgrade},
        Path,
    },
    response::IntoResponse,
};
use serde_json::json;

pub async fn job_ws(Path(_job_id): Path<String>, ws: WebSocketUpgrade) -> impl IntoResponse {
    ws.on_upgrade(send_job_events)
}

async fn send_job_events(mut socket: WebSocket) {
    let messages = [
        json!({
            "kind": "job_step_changed",
            "step": "mock_chapter_started",
        }),
        json!({
            "kind": "risk_score_changed",
            "score": 90,
            "action": "pause_for_human",
        }),
    ];

    for message in messages {
        if socket
            .send(Message::Text(message.to_string()))
            .await
            .is_err()
        {
            return;
        }
    }
}
