export type ReviewVerdict = "pass" | "blocked" | "revise" | "human_review" | (string & {});

export type CurrentReview = {
  final_verdict: ReviewVerdict;
  fatal_findings: number;
};

export type StartWriteChapterResponse = {
  job_id: string;
  accepted_scene_count: number;
  blocked_scene_count: number;
};

export type SettingsResponse = {
  provider_kind: string;
  api_key_configured: boolean;
};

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
    headers: {
      Accept: "application/json",
    },
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch current review");
  }

  return response.json() as Promise<CurrentReview>;
}

export async function startWriteChapter(): Promise<StartWriteChapterResponse> {
  const response = await fetch("/api/jobs/write-chapter", {
    method: "POST",
    headers: {
      Accept: "application/json",
    },
  });

  if (!response.ok) {
    throw await readError(response, "Failed to start chapter writing job");
  }

  return response.json() as Promise<StartWriteChapterResponse>;
}

export async function getSettings(): Promise<SettingsResponse> {
  const response = await fetch("/api/settings", {
    headers: {
      Accept: "application/json",
    },
  });

  if (!response.ok) {
    throw await readError(response, "Failed to fetch settings");
  }

  return response.json() as Promise<SettingsResponse>;
}
