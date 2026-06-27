export type ReviewVerdict = "pass" | "blocked" | "revise" | "human_review" | (string & {});

export type CurrentReview = {
  final_verdict: ReviewVerdict;
  fatal_findings: number;
  risk_score?: number | null;
  risk_action?: string | null;
};

export type StartWriteChapterResponse = {
  job_id: string;
  accepted_scene_count: number;
  blocked_scene_count: number;
};

export type SceneDraftSubmission = {
  scene_id: string | null;
  text: string;
};

export type StartWriteChapterRequest = {
  idempotency_key?: string;
  scene_drafts: SceneDraftSubmission[];
};

export type SettingsResponse = {
  provider_kind: string;
  api_key_configured: boolean;
};

export type CurrentReadModel = {
  novel: {
    title: string;
  };
  plotlines: Array<{
    name: string;
  }>;
  scenes: Array<{
    id: string;
    purpose: string;
    status: string;
    draft?: string | null;
  }>;
  latest_verdict?: {
    final_verdict: string;
    accepted_findings: Array<{
      severity: string;
      category: string;
      suggested_action: string;
      evidence: Array<{
        scene_id: string;
        quote: string;
      }>;
    }>;
    required_actions: string[];
  } | null;
  latest_risk?: {
    score: number;
    action: string;
  } | null;
};

export function getSessionToken(): string {
  return (
    window.localStorage.getItem("novelforge.sessionToken") ||
    import.meta.env.VITE_NOVELFORGE_SESSION_TOKEN ||
    "local-dev-token"
  );
}

function apiHeaders(hasJsonBody = false): HeadersInit {
  return {
    Accept: "application/json",
    ...(hasJsonBody ? { "Content-Type": "application/json" } : {}),
    "x-novelforge-session": getSessionToken(),
  };
}

async function readError(response: Response, action: string): Promise<Error> {
  let detail = "";

  try {
    detail = (await response.text()).trim();
  } catch {
    detail = "";
  }

  const statusText = response.statusText || "Unknown Error";
  const suffix = detail ? ` - ${detail}` : "";

  return new Error(`${action}: ${response.status} ${statusText}${suffix}`);
}

export async function getCurrentReview(): Promise<CurrentReview> {
  const response = await fetch("/api/review/current", {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch current review");
  }

  return response.json() as Promise<CurrentReview>;
}

export async function getCurrentReadModel(): Promise<CurrentReadModel> {
  const response = await fetch("/api/read-model/current", {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch current read model");
  }

  return response.json() as Promise<CurrentReadModel>;
}

export async function startWriteChapter(
  request?: StartWriteChapterRequest,
): Promise<StartWriteChapterResponse> {
  const response = await fetch("/api/jobs/write-chapter", {
    method: "POST",
    headers: apiHeaders(Boolean(request)),
    ...(request ? { body: JSON.stringify(request) } : {}),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to start chapter writing job");
  }

  return response.json() as Promise<StartWriteChapterResponse>;
}

export async function getSettings(): Promise<SettingsResponse> {
  const response = await fetch("/api/settings", {
    headers: apiHeaders(),
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch settings");
  }

  return response.json() as Promise<SettingsResponse>;
}
