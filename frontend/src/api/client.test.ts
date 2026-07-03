import { afterEach, describe, expect, it, vi } from "vitest";

import {
  applyRevisionHunk,
  confirmQualityReport,
  createCharacter,
  createMasterOutlineBranch,
  deferGuidedSetupCrossValidation,
  createNovel,
  getMasterOutline,
  getNovelSettings,
  getWorldBible,
  exportNovel,
  listChapters,
  listCharacters,
  listInterventions,
  listMasterOutlineBranches,
  mergeMasterOutlineBranch,
  mergeSelectedMasterOutlineBranch,
  produceNextChapterPlan,
  resolveIntervention,
  getCurrentReview,
  getDiagnostics,
  getOperations,
  getQualityReport,
  listNovels,
  recoverDraftConflict,
  recoverProviderConfig,
  startGeneratePreview,
  startV2ChapterWrite,
  startWriteChapter,
  abandonMasterOutlineBranch,
  upsertWorldBible,
  completeGuidedSetup,
  getGuidedSetupDraft,
  upsertGuidedSetupDraft,
  upsertMasterOutline,
  upsertNovelSettings,
} from "./client";

describe("api client", () => {
  afterEach(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });

  it("posts character creation requests", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        id: "char-guardian",
        novel_id: "novel-1",
        name: "护法者",
        aliases: [],
        role: "guardian",
        traits: ["见证传承"],
        relationships: [],
        arc_stage: "supporting",
        arc_beats: [],
        rule_bindings: [],
        first_appearance_chapter: 1,
        status: "active",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      createCharacter("novel-1", {
        name: "护法者",
        aliases: [],
        role: "guardian",
        traits: ["见证传承"],
        relationships: [],
        arc_stage: "supporting",
        arc_beats: [],
        rule_bindings: [],
        first_appearance_chapter: 1,
        status: "active",
      }),
    ).resolves.toMatchObject({ id: "char-guardian", name: "护法者" });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/characters", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        name: "护法者",
        aliases: [],
        role: "guardian",
        traits: ["见证传承"],
        relationships: [],
        arc_stage: "supporting",
        arc_beats: [],
        rule_bindings: [],
        first_appearance_chapter: 1,
        status: "active",
      }),
    });
  });

  it("posts guided setup cross-validation deferrals", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        id: "intervention-1",
        point: "cross_entity_validation",
        label: "初始交叉校验",
        description: "BeatMissed：缺少必须发生事件：护法者见证传承（fatal）",
        actions: ["modify", "ignore"],
        status: "pending",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      deferGuidedSetupCrossValidation("novel-1", {
        severity: "fatal",
        category: "BeatMissed",
        message: "缺少必须发生事件：护法者见证传承",
      }),
    ).resolves.toMatchObject({
      point: "cross_entity_validation",
      status: "pending",
    });

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/novels/novel-1/guided-setup/defer-cross-validation",
      {
        method: "POST",
        headers: expect.objectContaining({
          Accept: "application/json",
          "Content-Type": "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
        body: JSON.stringify({
          severity: "fatal",
          category: "BeatMissed",
          message: "缺少必须发生事件：护法者见证传承",
        }),
      },
    );
  });

  it("roundtrips novel default length target settings", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce({
        ok: true,
        json: vi.fn().mockResolvedValue({
          novel_id: "novel-1",
          default_length_target_min: 5000,
          default_length_target_max: 6000,
        }),
      })
      .mockResolvedValueOnce({
        ok: true,
        json: vi.fn().mockResolvedValue({
          novel_id: "novel-1",
          default_length_target_min: 5200,
          default_length_target_max: 5600,
        }),
      });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getNovelSettings("novel-1")).resolves.toMatchObject({
      default_length_target_min: 5000,
      default_length_target_max: 6000,
    });
    await expect(
      upsertNovelSettings("novel-1", {
        default_length_target_min: 5200,
        default_length_target_max: 5600,
      }),
    ).resolves.toMatchObject({
      default_length_target_min: 5200,
      default_length_target_max: 5600,
    });

    expect(fetchMock).toHaveBeenNthCalledWith(1, "/api/novels/novel-1/settings", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
    expect(fetchMock).toHaveBeenNthCalledWith(2, "/api/novels/novel-1/settings", {
      method: "PUT",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        default_length_target_min: 5200,
        default_length_target_max: 5600,
      }),
    });
  });

  it("roundtrips guided setup interview drafts", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce({
        ok: true,
        json: vi.fn().mockResolvedValue({
          current_step: "world",
          draft: {
            premise: "废柴觉醒封印灵根",
            characters: "主角林越，护法者未定",
          },
          updated_at: "2026-07-01T00:00:00Z",
        }),
      })
      .mockResolvedValueOnce({
        ok: true,
        json: vi.fn().mockResolvedValue({
          current_step: "arcs",
          draft: {
            premise: "废柴觉醒封印灵根",
            characters: "主角林越，护法者未定",
            world: "九霄大陆",
          },
          updated_at: "2026-07-01T00:01:00Z",
        }),
      });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getGuidedSetupDraft("novel-1")).resolves.toMatchObject({
      current_step: "world",
      draft: { premise: "废柴觉醒封印灵根" },
    });
    await expect(
      upsertGuidedSetupDraft("novel-1", {
        current_step: "arcs",
        draft: {
          premise: "废柴觉醒封印灵根",
          characters: "主角林越，护法者未定",
          world: "九霄大陆",
        },
      }),
    ).resolves.toMatchObject({ current_step: "arcs" });

    expect(fetchMock).toHaveBeenNthCalledWith(
      1,
      "/api/novels/novel-1/guided-setup/draft",
      {
        headers: expect.objectContaining({
          Accept: "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
      },
    );
    expect(fetchMock).toHaveBeenNthCalledWith(
      2,
      "/api/novels/novel-1/guided-setup/draft",
      {
        method: "PUT",
        headers: expect.objectContaining({
          Accept: "application/json",
          "Content-Type": "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
        body: JSON.stringify({
          current_step: "arcs",
          draft: {
            premise: "废柴觉醒封印灵根",
            characters: "主角林越，护法者未定",
            world: "九霄大陆",
          },
        }),
      },
    );
  });

  it("throws a clear error when the current review request fails", async () => {
    vi.stubGlobal(
      "fetch",
      vi.fn().mockResolvedValue({
        ok: false,
        status: 503,
        statusText: "Service Unavailable",
        text: () => Promise.resolve("review service offline"),
      }),
    );

    await expect(getCurrentReview()).rejects.toThrow(
      "Failed to fetch current review: 503 Service Unavailable - review service offline",
    );
  });

  it("sends the local session token header by default", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: () => Promise.resolve({ final_verdict: "blocked", fatal_findings: 1 }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await getCurrentReview();

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/review/current",
      expect.objectContaining({
        headers: expect.objectContaining({
          "x-novelforge-session": "local-dev-token",
        }),
      }),
    );
  });

  it("fetches the current quality report", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        final_verdict: "blocked",
        fatal_count: 1,
        important_count: 0,
        suggestion_count: 0,
        human_confirmation_required: true,
        false_positive_state: "unreviewed",
        human_confirmation_state: "required",
        explanations: [
          {
            severity: "fatal",
            category: "hidden_knowledge",
            evidence_quote: "hidden ember secret",
            suggested_action: "Rewrite as suspicion.",
          },
        ],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getQualityReport()).resolves.toMatchObject({
      final_verdict: "blocked",
      fatal_count: 1,
      human_confirmation_required: true,
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/quality-report/current", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("posts quality confirmation actions", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        false_positive_state: "marked_false_positive",
        human_confirmation_state: "confirmed",
        message: "Finding marked as false positive after human review.",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(confirmQualityReport(null, "mark_false_positive")).resolves.toMatchObject({
      false_positive_state: "marked_false_positive",
      human_confirmation_state: "confirmed",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/quality-report/confirmation", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({ action: "mark_false_positive" }),
    });
  });

  it("starts provider generation previews", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({ job_id: "job-preview-1" }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      startGeneratePreview({ prompt: "写一章。", operation: "draft_chapter", novel_id: "novel-1" }),
    ).resolves.toEqual({ job_id: "job-preview-1" });

    expect(fetchMock).toHaveBeenCalledWith("/api/jobs/generate-preview", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        prompt: "写一章。",
        operation: "draft_chapter",
        novel_id: "novel-1",
      }),
    });
  });

  it("fetches V2 chapters for a novel", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        chapters: [
          {
            chapter_id: "chapter-1",
            novel_id: "novel-1",
            chapter_number: 1,
            title: "第一章 余烬",
            draft: "",
            content: "夜色如墨。",
            annotations: [],
            word_count: 5,
            length_target_min: 7000,
            length_target_max: 10000,
            status: "writing",
            created_at: "2026-07-01T00:00:00Z",
            updated_at: "2026-07-01T00:00:00Z",
            published_at: null,
          },
        ],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(listChapters("novel-1")).resolves.toMatchObject({
      chapters: [
        {
          chapter_id: "chapter-1",
          title: "第一章 余烬",
          content: "夜色如墨。",
          status: "writing",
        },
      ],
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/chapters", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("posts revision hunk decisions for a chapter", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        hunk_id: "hunk-1",
        action: "accept",
        chapter_id: "chapter-1",
        content: "林越已经没有退路。",
        word_count: 9,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      applyRevisionHunk("novel-1", "chapter-1", {
        hunk_id: "hunk-1",
        before: "林越还有退路。",
        after: "林越已经没有退路。",
        action: "accept",
      }),
    ).resolves.toMatchObject({
      hunk_id: "hunk-1",
      action: "accept",
      content: "林越已经没有退路。",
    });

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/novels/novel-1/chapters/chapter-1/revision-hunks",
      {
        method: "POST",
        headers: expect.objectContaining({
          Accept: "application/json",
          "Content-Type": "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
        body: JSON.stringify({
          hunk_id: "hunk-1",
          before: "林越还有退路。",
          after: "林越已经没有退路。",
          action: "accept",
        }),
      },
    );
  });

  it("posts master outline branch decisions", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        id: "branch-1",
        parent_outline_id: "outline-1",
        label: "主角黑化线",
        status: "Merged",
        merged_from_branch_id: "branch-1",
        created_at: "2026-07-01T00:01:00Z",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(mergeMasterOutlineBranch("novel-1", "branch-1")).resolves.toMatchObject({
      id: "branch-1",
      status: "Merged",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/outline/branches/branch-1/merge", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });

    await abandonMasterOutlineBranch("novel-1", "branch-1");
    expect(fetchMock).toHaveBeenLastCalledWith(
      "/api/novels/novel-1/outline/branches/branch-1/abandon",
      {
        method: "POST",
        headers: expect.objectContaining({
          Accept: "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
      },
    );
  });

  it("posts master outline branch fork requests", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        id: "branch-1",
        parent_outline_id: "outline-1",
        label: "主角黑化线",
        status: "Active",
        merged_from_branch_id: null,
        created_at: "2026-07-01T00:01:00Z",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      createMasterOutlineBranch("novel-1", { label: "主角黑化线" }),
    ).resolves.toMatchObject({
      id: "branch-1",
      status: "Active",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/outline/branches", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({ label: "主角黑化线" }),
    });
  });

  it("posts selected master outline branch merge decisions", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        id: "branch-1",
        parent_outline_id: "outline-1",
        label: "主角黑化线",
        status: "Merged",
        merged_from_branch_id: "branch-1",
        created_at: "2026-07-01T00:01:00Z",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      mergeSelectedMasterOutlineBranch("novel-1", "branch-1", {
        selections: [
          {
            kind: "outline_title",
            label: "总纲标题",
            decision: "use_branch",
          },
          {
            kind: "arc_title",
            label: "Arc 1",
            decision: "keep_main",
          },
        ],
      }),
    ).resolves.toMatchObject({
      id: "branch-1",
      status: "Merged",
    });

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/novels/novel-1/outline/branches/branch-1/merge-selected",
      {
        method: "POST",
        headers: expect.objectContaining({
          Accept: "application/json",
          "Content-Type": "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
        body: JSON.stringify({
          selections: [
            {
              kind: "outline_title",
              label: "总纲标题",
              decision: "use_branch",
            },
            {
              kind: "arc_title",
              label: "Arc 1",
              decision: "keep_main",
            },
          ],
        }),
      },
    );
  });

  it("lists master outline branches with diff summaries", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        branches: [
          {
            id: "branch-1",
            parent_outline_id: "outline-1",
            label: "主角黑化线",
            status: "Active",
            parent_label: "九霄之巅",
            diff_summary: "九霄之巅 → 九霄之巅：黑化线；首个 Arc：黑化复仇",
            conflict_count: 2,
            diff_items: [
              {
                kind: "outline_title",
                label: "总纲标题",
                before: "九霄之巅",
                after: "九霄之巅：黑化线",
              },
            ],
            created_at: "2026-07-01T00:01:00Z",
          },
        ],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(listMasterOutlineBranches("novel-1")).resolves.toMatchObject({
      branches: [
        {
          id: "branch-1",
          label: "主角黑化线",
          conflict_count: 2,
          diff_items: [
            {
              kind: "outline_title",
              label: "总纲标题",
              before: "九霄之巅",
              after: "九霄之巅：黑化线",
            },
          ],
        },
      ],
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/outline/branches", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("fetches V2 outline, world bible, and characters", async () => {
    const fetchMock = vi
      .fn()
      .mockResolvedValueOnce({
        ok: true,
        json: vi.fn().mockResolvedValue({
          outline_id: "outline-1",
          novel_id: "novel-1",
          title: "九霄之巅",
          premise: "废柴少年踏上巅峰",
          ending_anchor: "站在九霄之巅",
          version: 1,
          arcs: [],
        }),
      })
      .mockResolvedValueOnce({
        ok: true,
        json: vi.fn().mockResolvedValue({
          novel_id: "novel-1",
          settings: [{ kind: "power", name: "修仙体系" }],
          rules: [{ id: "rule-1", description: "突破消耗寿命" }],
          locations: [],
          timeline: [],
          version: 1,
        }),
      })
      .mockResolvedValueOnce({
        ok: true,
        json: vi.fn().mockResolvedValue({
          characters: [
            {
              id: "char-1",
              novel_id: "novel-1",
              name: "林越",
              aliases: ["林少"],
              role: "protagonist",
              traits: ["骄傲"],
              relationships: [],
              arc_stage: "awakening",
              arc_beats: [],
              rule_bindings: [],
              first_appearance_chapter: 1,
              status: "active",
            },
          ],
        }),
      });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getMasterOutline("novel-1")).resolves.toMatchObject({ title: "九霄之巅" });
    await expect(getWorldBible("novel-1")).resolves.toMatchObject({
      rules: [{ id: "rule-1", description: "突破消耗寿命" }],
    });
    await expect(listCharacters("novel-1")).resolves.toMatchObject({
      characters: [{ name: "林越", aliases: ["林少"] }],
    });

    expect(fetchMock).toHaveBeenNthCalledWith(1, "/api/novels/novel-1/outline", {
      headers: expect.objectContaining({ "x-novelforge-session": "local-dev-token" }),
    });
    expect(fetchMock).toHaveBeenNthCalledWith(2, "/api/novels/novel-1/world-bible", {
      headers: expect.objectContaining({ "x-novelforge-session": "local-dev-token" }),
    });
    expect(fetchMock).toHaveBeenNthCalledWith(3, "/api/novels/novel-1/characters", {
      headers: expect.objectContaining({ "x-novelforge-session": "local-dev-token" }),
    });
  });

  it("puts world bible updates", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        novel_id: "novel-1",
        settings: [],
        rules: [{ description: "突破消耗寿命", scope: "Hard", breakable: false }],
        locations: [],
        timeline: [],
        version: 2,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      upsertWorldBible("novel-1", {
        settings: [],
        rules: [{ description: "突破消耗寿命", scope: "Hard", breakable: false }],
        locations: [],
        timeline: [],
      }),
    ).resolves.toMatchObject({ version: 2 });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/world-bible", {
      method: "PUT",
      headers: expect.objectContaining({
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        settings: [],
        rules: [{ description: "突破消耗寿命", scope: "Hard", breakable: false }],
        locations: [],
        timeline: [],
      }),
    });
  });

  it("puts master outline updates", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        outline_id: "outline-2",
        novel_id: "novel-1",
        title: "九霄之巅",
        premise: "废柴少年踏上巅峰",
        ending_anchor: "主角站在九霄之巅",
        version: 2,
        arcs: [
          {
            index: 1,
            title: "深渊觉醒",
            summary: "废柴现世到传承觉醒",
            chapter_range_start: 1,
            chapter_range_end: 15,
            status: "Draft",
            beats: [
              {
                beat_type: "Choice",
                chapter_slot: 2,
                anchored: true,
                intensity: 0.5,
                summary: "选择黑化支线",
                constraints: [],
                foreshadowing: [],
                character_refs: [],
                plotlines: [],
                dependencies: [],
                sort_order: 0,
              },
              {
                beat_type: "Setup",
                chapter_slot: 1,
                anchored: true,
                intensity: 0.3,
                summary: "废柴现世",
                constraints: [],
                foreshadowing: [],
                character_refs: [],
                plotlines: [],
                dependencies: [],
                sort_order: 1,
              },
            ],
          },
        ],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      upsertMasterOutline("novel-1", {
        title: "九霄之巅",
        premise: "废柴少年踏上巅峰",
        ending_anchor: "主角站在九霄之巅",
        arcs: [
          {
            index: 1,
            title: "深渊觉醒",
            summary: "废柴现世到传承觉醒",
            chapter_range_start: 1,
            chapter_range_end: 15,
            status: "Draft",
            beats: [
              {
                beat_type: "Choice",
                chapter_slot: 2,
                anchored: true,
                intensity: 0.5,
                summary: "选择黑化支线",
                constraints: [],
                foreshadowing: [],
                character_refs: [],
                plotlines: [],
                dependencies: [],
                sort_order: 0,
              },
              {
                beat_type: "Setup",
                chapter_slot: 1,
                anchored: true,
                intensity: 0.3,
                summary: "废柴现世",
                constraints: [],
                foreshadowing: [],
                character_refs: [],
                plotlines: [],
                dependencies: [],
                sort_order: 1,
              },
            ],
          },
        ],
      }),
    ).resolves.toMatchObject({ version: 2 });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/outline", {
      method: "PUT",
      headers: expect.objectContaining({
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        title: "九霄之巅",
        premise: "废柴少年踏上巅峰",
        ending_anchor: "主角站在九霄之巅",
        arcs: [
          {
            index: 1,
            title: "深渊觉醒",
            summary: "废柴现世到传承觉醒",
            chapter_range_start: 1,
            chapter_range_end: 15,
            status: "Draft",
            beats: [
              {
                beat_type: "Choice",
                chapter_slot: 2,
                anchored: true,
                intensity: 0.5,
                summary: "选择黑化支线",
                constraints: [],
                foreshadowing: [],
                character_refs: [],
                plotlines: [],
                dependencies: [],
                sort_order: 0,
              },
              {
                beat_type: "Setup",
                chapter_slot: 1,
                anchored: true,
                intensity: 0.3,
                summary: "废柴现世",
                constraints: [],
                foreshadowing: [],
                character_refs: [],
                plotlines: [],
                dependencies: [],
                sort_order: 1,
              },
            ],
          },
        ],
      }),
    });
  });

  it("posts guided setup completion for outline, world bible, and characters", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        outline: {
          outline_id: "outline-1",
          novel_id: "novel-1",
          title: "默认总纲",
          premise: "林越被家族抛弃后觉醒封印灵根",
          ending_anchor: "站在九霄之巅",
          version: 1,
          arcs: [],
        },
        world_bible: {
          novel_id: "novel-1",
          settings: [{ kind: "power", name: "修仙体系" }],
          rules: [{ id: "rule-1", description: "强行突破消耗寿命" }],
          locations: [],
          timeline: [],
          version: 1,
        },
        characters: [
          {
            id: "char-1",
            novel_id: "novel-1",
            name: "林越",
            aliases: [],
            role: "protagonist",
            traits: ["骄傲"],
            relationships: [],
            arc_stage: "awakening",
            arc_beats: [],
            rule_bindings: [],
            first_appearance_chapter: 1,
            status: "active",
          },
        ],
        initial_cross_validation: {
          finding_count: 0,
          findings: [],
        },
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      completeGuidedSetup("novel-1", {
        premise: "林越被家族抛弃后觉醒封印灵根",
        ending_anchor: "站在九霄之巅",
        characters: [
          {
            name: "林越",
            aliases: [],
            role: "protagonist",
            traits: ["骄傲"],
            relationships: [],
            arc_stage: "awakening",
            arc_beats: [],
            rule_bindings: [],
            first_appearance_chapter: 1,
            status: "active",
          },
        ],
        world_bible: {
          settings: [{ kind: "power", name: "修仙体系" }],
          rules: [{ id: "rule-1", description: "强行突破消耗寿命" }],
          locations: [],
          timeline: [],
        },
        arcs: [
          {
            index: 1,
            title: "深渊觉醒",
            summary: "废柴现世到传承觉醒",
            chapter_range_start: 1,
            chapter_range_end: 15,
            status: "Draft",
            beats: [],
          },
        ],
      }),
    ).resolves.toMatchObject({
      outline: { premise: "林越被家族抛弃后觉醒封印灵根" },
      world_bible: { rules: [{ id: "rule-1" }] },
      characters: [{ name: "林越" }],
      initial_cross_validation: { finding_count: 0 },
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/guided-setup/complete", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        premise: "林越被家族抛弃后觉醒封印灵根",
        ending_anchor: "站在九霄之巅",
        characters: [
          {
            name: "林越",
            aliases: [],
            role: "protagonist",
            traits: ["骄傲"],
            relationships: [],
            arc_stage: "awakening",
            arc_beats: [],
            rule_bindings: [],
            first_appearance_chapter: 1,
            status: "active",
          },
        ],
        world_bible: {
          settings: [{ kind: "power", name: "修仙体系" }],
          rules: [{ id: "rule-1", description: "强行突破消耗寿命" }],
          locations: [],
          timeline: [],
        },
        arcs: [
          {
            index: 1,
            title: "深渊觉醒",
            summary: "废柴现世到传承觉醒",
            chapter_range_start: 1,
            chapter_range_end: 15,
            status: "Draft",
            beats: [],
          },
        ],
      }),
    });
  });

  it("posts the produce next chapter plan request", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        mode: "series_closed_loop",
        stages: ["paused_for_human"],
        history: [{ stage: "paused_for_human", status: "waiting" }],
        pending_intervention: {
          id: "019f1b5a-0000-7000-8000-000000000001",
          point: "pacing_allocation",
          label: "节奏分配",
          description: "审阅本章节奏强度和篇幅分配。",
          actions: ["approve", "modify", "reject"],
        },
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      produceNextChapterPlan("novel-1", {
        human_intervention_required: true,
        intervention_point: "pacing_allocation",
      }),
    ).resolves.toMatchObject({
      stages: ["paused_for_human"],
      pending_intervention: {
        id: "019f1b5a-0000-7000-8000-000000000001",
        point: "pacing_allocation",
        actions: ["approve", "modify", "reject"],
      },
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/chapters/next-plan", {
      method: "POST",
      headers: expect.objectContaining({
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        human_intervention_required: true,
        intervention_point: "pacing_allocation",
      }),
    });
  });

  it("fetches pending interventions for a novel", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        interventions: [
          {
            id: "019f1b5a-0000-7000-8000-000000000001",
            point: "pacing_allocation",
            label: "节奏分配",
            description: "审阅本章节奏强度和篇幅分配。",
            actions: ["approve", "modify", "reject"],
            status: "pending",
            decision: null,
            decision_note: null,
          },
        ],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(listInterventions("novel-1", "pending")).resolves.toMatchObject({
      interventions: [
        {
          id: "019f1b5a-0000-7000-8000-000000000001",
          status: "pending",
          actions: ["approve", "modify", "reject"],
        },
      ],
    });

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/novels/novel-1/interventions?status=pending",
      {
        headers: expect.objectContaining({
          "x-novelforge-session": "local-dev-token",
        }),
      },
    );
  });

  it("posts intervention decisions", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        intervention_id: "019f1b5a-0000-7000-8000-000000000001",
        status: "resolved",
        decision: "modify",
        decision_note: "第二幕节奏放慢一章",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(
      resolveIntervention("novel-1", "intervention-1", {
        decision: "modify",
        decision_note: "第二幕节奏放慢一章",
      }),
    ).resolves.toMatchObject({
      intervention_id: "019f1b5a-0000-7000-8000-000000000001",
      status: "resolved",
      decision: "modify",
      decision_note: "第二幕节奏放慢一章",
    });

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/novels/novel-1/interventions/intervention-1/resolve",
      {
        method: "POST",
        headers: expect.objectContaining({
          "Content-Type": "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
        body: JSON.stringify({
          decision: "modify",
          decision_note: "第二幕节奏放慢一章",
        }),
      },
    );
  });

  it("posts provider recovery checks", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        action: "provider-config",
        status: "needs_user_action",
        message: "Set environment variable NOVELFORGE_TEST_KEY and retry provider health check.",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(recoverProviderConfig()).resolves.toMatchObject({
      action: "provider-config",
      status: "needs_user_action",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/recovery/provider-config", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("posts draft conflict recovery checks", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        action: "draft-conflict",
        status: "needs_user_action",
        message: "Reload scene or keep local copy before saving again.",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(recoverDraftConflict()).resolves.toMatchObject({
      action: "draft-conflict",
      status: "needs_user_action",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/recovery/draft-conflict", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("exports novels as txt when requested", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      text: vi.fn().mockResolvedValue("第 1 章 破晓\n正文"),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(exportNovel("novel-1", "txt")).resolves.toBe("第 1 章 破晓\n正文");

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/export?format=txt", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("posts submitted scene drafts when starting chapter writing", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        job_id: "job-1",
        accepted_scene_count: 1,
        blocked_scene_count: 0,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await startWriteChapter({
      scene_drafts: [{ scene_id: null, text: "Lin Chen hides the ember clue." }],
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/jobs/write-chapter", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        scene_drafts: [{ scene_id: null, text: "Lin Chen hides the ember clue." }],
      }),
    });
  });

  it("posts submitted scene drafts to the V2 chapter write route", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        job_id: "job-1",
        accepted_scene_count: 1,
        blocked_scene_count: 0,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await startV2ChapterWrite("novel-1", "chapter-1", {
      idempotency_key: "write-1",
      novel_id: "novel-1",
      scene_drafts: [{ scene_id: null, text: "Lin Chen hides the ember clue." }],
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels/novel-1/chapters/chapter-1/write", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        idempotency_key: "write-1",
        novel_id: "novel-1",
        scene_drafts: [{ scene_id: null, text: "Lin Chen hides the ember clue." }],
      }),
    });
  });

  it("keeps chapter writing requests bodyless when no draft is submitted", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        job_id: "job-1",
        accepted_scene_count: 2,
        blocked_scene_count: 1,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await startWriteChapter();

    expect(fetchMock).toHaveBeenCalledWith("/api/jobs/write-chapter", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });

    const [, init] = fetchMock.mock.calls[0] as [string, RequestInit];
    expect(init.headers).not.toHaveProperty("Content-Type");
    expect(init).not.toHaveProperty("body");
  });

  it("lists novels from the novels endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({ novels: [] }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(listNovels()).resolves.toEqual({ novels: [] });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels", {
      method: "GET",
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("creates a novel through the novels endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "Ash Crown",
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await createNovel({
      title: "Ash Crown",
      target_reader: "Progression readers",
      long_term_promise: "A fallen heir rebuilds a flame empire.",
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/novels", {
      method: "POST",
      headers: expect.objectContaining({
        Accept: "application/json",
        "Content-Type": "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
      body: JSON.stringify({
        title: "Ash Crown",
        target_reader: "Progression readers",
        long_term_promise: "A fallen heir rebuilds a flame empire.",
      }),
    });
  });

  it("loads diagnostics from the diagnostics endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        total_llm_calls: 2,
        total_tokens: 40,
        average_latency_ms: 200,
        error_count: 1,
        blocked_call_count: 1,
        human_intervention_count: 1,
        blocker_rate_percent: 25,
        human_intervention_rate_percent: 25,
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getDiagnostics()).resolves.toEqual({
      total_llm_calls: 2,
      total_tokens: 40,
      average_latency_ms: 200,
      error_count: 1,
      blocked_call_count: 1,
      human_intervention_count: 1,
      blocker_rate_percent: 25,
      human_intervention_rate_percent: 25,
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/diagnostics", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("loads operations from the operations endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        operations: [
          {
            operation_kind: "backup",
            status: "ok",
            message: "backup created",
            created_at: "123",
          },
        ],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await expect(getOperations()).resolves.toEqual({
      operations: [
        {
          operation_kind: "backup",
          status: "ok",
          message: "backup created",
          created_at: "123",
        },
      ],
    });

    expect(fetchMock).toHaveBeenCalledWith("/api/operations", {
      headers: expect.objectContaining({
        Accept: "application/json",
        "x-novelforge-session": "local-dev-token",
      }),
    });
  });

  it("exports a novel through the novel export endpoint", async () => {
    const fetchMock = vi.fn().mockResolvedValue({
      ok: true,
      json: vi.fn().mockResolvedValue({
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "Ash Crown",
        chapters: [],
        audit_records: [],
        plotlines: [],
      }),
    });
    vi.stubGlobal("fetch", fetchMock);

    await exportNovel("00000000-0000-0000-0000-000000000201");

    expect(fetchMock).toHaveBeenCalledWith(
      "/api/novels/00000000-0000-0000-0000-000000000201/export?format=json",
      {
        headers: expect.objectContaining({
          Accept: "application/json",
          "x-novelforge-session": "local-dev-token",
        }),
      },
    );
  });
});
