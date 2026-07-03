import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { editorScenes, useEditorStore } from "../stores/editorStore";
import { useSessionStore } from "../stores/sessionStore";
import { Editor } from "./Editor";

vi.mock("../api/client", async () => {
  const actual = await vi.importActual<typeof import("../api/client")>("../api/client");

  return {
    ...actual,
    applyRevisionHunk: vi.fn(),
    cancelJob: vi.fn(),
    getMasterOutline: vi.fn(),
    getNovelSettings: vi.fn(),
    getSceneDraft: vi.fn(),
    getWorldBible: vi.fn(),
    upsertWorldBible: vi.fn(),
    listCharacters: vi.fn(),
    createCharacter: vi.fn(),
    listChapters: vi.fn(),
    listInterventions: vi.fn(),
    produceNextChapterPlan: vi.fn(),
    completeGuidedSetup: vi.fn(),
    deferGuidedSetupCrossValidation: vi.fn(),
    getGuidedSetupDraft: vi.fn(),
    upsertGuidedSetupDraft: vi.fn(),
    createRevisionRepairJob: vi.fn(),
    recoverDraftConflict: vi.fn(),
    resolveIntervention: vi.fn(),
    retryJob: vi.fn(),
    saveSceneDraft: vi.fn(),
    startV2ChapterWrite: vi.fn(),
    startWriteChapter: vi.fn(),
    upsertNovelSettings: vi.fn(),
  };
});

import {
  applyRevisionHunk,
  cancelJob,
  getMasterOutline,
  getNovelSettings,
  getSceneDraft,
  getWorldBible,
  upsertWorldBible,
  listCharacters,
  createCharacter,
  listChapters,
  listInterventions,
  produceNextChapterPlan,
  completeGuidedSetup,
  deferGuidedSetupCrossValidation,
  getGuidedSetupDraft,
  upsertGuidedSetupDraft,
  createRevisionRepairJob,
  recoverDraftConflict,
  resolveIntervention,
  retryJob,
  saveSceneDraft,
  startV2ChapterWrite,
  startWriteChapter,
  upsertNovelSettings,
} from "../api/client";

const mockedApplyRevisionHunk = vi.mocked(applyRevisionHunk);
const mockedCancelJob = vi.mocked(cancelJob);
const mockedGetMasterOutline = vi.mocked(getMasterOutline);
const mockedGetNovelSettings = vi.mocked(getNovelSettings);
const mockedGetSceneDraft = vi.mocked(getSceneDraft);
const mockedGetWorldBible = vi.mocked(getWorldBible);
const mockedUpsertWorldBible = vi.mocked(upsertWorldBible);
const mockedListCharacters = vi.mocked(listCharacters);
const mockedCreateCharacter = vi.mocked(createCharacter);
const mockedListChapters = vi.mocked(listChapters);
const mockedListInterventions = vi.mocked(listInterventions);
const mockedProduceNextChapterPlan = vi.mocked(produceNextChapterPlan);
const mockedCompleteGuidedSetup = vi.mocked(completeGuidedSetup);
const mockedDeferGuidedSetupCrossValidation = vi.mocked(deferGuidedSetupCrossValidation);
const mockedGetGuidedSetupDraft = vi.mocked(getGuidedSetupDraft);
const mockedUpsertGuidedSetupDraft = vi.mocked(upsertGuidedSetupDraft);
const mockedCreateRevisionRepairJob = vi.mocked(createRevisionRepairJob);
const mockedRecoverDraftConflict = vi.mocked(recoverDraftConflict);
const mockedResolveIntervention = vi.mocked(resolveIntervention);
const mockedRetryJob = vi.mocked(retryJob);
const mockedSaveSceneDraft = vi.mocked(saveSceneDraft);
const mockedStartV2ChapterWrite = vi.mocked(startV2ChapterWrite);
const mockedStartWriteChapter = vi.mocked(startWriteChapter);
const mockedUpsertNovelSettings = vi.mocked(upsertNovelSettings);

function resetEditorStore() {
  useEditorStore.setState(useEditorStore.getInitialState(), true);
}

function resetSessionStore() {
  useSessionStore.setState({
    currentTaskId: null,
    websocketStatus: "idle",
    acceptedSceneCount: 0,
    blockedSceneCount: 0,
    currentJobStep: null,
    riskScore: 0,
    riskAction: null,
    currentNovelId: null,
    currentNovelName: "Ember Ascendant",
    currentPage: "dashboard",
    characterChangeDetailContext: null,
    agentStatuses: [],
    liveGenerationJobId: null,
    liveGenerationOperation: null,
    liveGeneratedText: "",
    liveGenerationSequence: 0,
    liveGenerationStatus: "idle",
    liveGenerationError: null,
    liveGenerationInterruption: null,
    streamAnnotations: [],
    revisionHunks: [],
    language: "zh",
    theme: "light",
  });
}

function mockCurrentChapter() {
  mockedListChapters.mockResolvedValue({
    chapters: [
      {
        chapter_id: "00000000-0000-0000-0000-000000000301",
        novel_id: "00000000-0000-0000-0000-000000000201",
        chapter_number: 1,
        title: "第一章",
        draft: "",
        content: "",
        annotations: [],
        word_count: 0,
        length_target_min: null,
        length_target_max: null,
        status: "draft",
        created_at: "2026-07-01T00:00:00Z",
        updated_at: "2026-07-01T00:00:00Z",
        published_at: null,
      },
    ],
  });
}

describe("Editor", () => {
  beforeEach(() => {
    window.localStorage.removeItem("novelforge.editor.defaultWordCountTarget");
    resetEditorStore();
    resetSessionStore();
    mockedGetMasterOutline.mockResolvedValue({
      outline_id: "outline-1",
      novel_id: "00000000-0000-0000-0000-000000000201",
      title: "默认总纲",
      premise: "",
      ending_anchor: "",
      version: 1,
      arcs: [],
    });
    mockedGetWorldBible.mockResolvedValue({
      novel_id: "00000000-0000-0000-0000-000000000201",
      version: 1,
      settings: [],
      rules: [],
      locations: [],
      timeline: [],
    });
    mockedGetNovelSettings.mockResolvedValue({
      novel_id: "00000000-0000-0000-0000-000000000201",
      default_length_target_min: 7000,
      default_length_target_max: 10000,
    });
    mockedListCharacters.mockResolvedValue({ characters: [] });
    mockedGetGuidedSetupDraft.mockResolvedValue({
      current_step: null,
      draft: {},
      updated_at: "",
    });
    mockedUpsertGuidedSetupDraft.mockResolvedValue({
      current_step: null,
      draft: {},
      updated_at: "2026-07-01T00:00:00Z",
    });
  });

  afterEach(() => {
    vi.useRealTimers();
    window.localStorage.removeItem("novelforge.editor.defaultWordCountTarget");
    mockedApplyRevisionHunk.mockReset();
    mockedCancelJob.mockReset();
    mockedGetSceneDraft.mockReset();
    mockedGetNovelSettings.mockReset();
    mockedGetWorldBible.mockReset();
    mockedUpsertWorldBible.mockReset();
    mockedListCharacters.mockReset();
    mockedCreateCharacter.mockReset();
    mockedListChapters.mockReset();
    mockedListInterventions.mockReset();
    mockedProduceNextChapterPlan.mockReset();
    mockedCompleteGuidedSetup.mockReset();
    mockedDeferGuidedSetupCrossValidation.mockReset();
    mockedGetGuidedSetupDraft.mockReset();
    mockedUpsertGuidedSetupDraft.mockReset();
    mockedCreateRevisionRepairJob.mockReset();
    mockedResolveIntervention.mockReset();
    mockedRecoverDraftConflict.mockReset();
    mockedRetryJob.mockReset();
    mockedSaveSceneDraft.mockReset();
    mockedStartV2ChapterWrite.mockReset();
    mockedStartWriteChapter.mockReset();
    mockedUpsertNovelSettings.mockReset();
    resetEditorStore();
    resetSessionStore();
  });

  it("shows a clean empty editor state before a novel is selected", () => {
    render(<Editor />);

    expect(screen.getByRole("heading", { name: "编辑器" })).toBeTruthy();
    expect(screen.getByText("请先创建或选择一部小说。")).toBeTruthy();
    expect(screen.getByRole("button", { name: "提交章节" })).toHaveProperty("disabled", true);
    expect(screen.queryByText("第七章：债炉")).toBeNull();
    expect(screen.queryByText("提升烬债压力")).toBeNull();
    expect(screen.queryByText("存在信息泄露，需重写或引用已确认的证据。")).toBeNull();

    expect(screen.queryByText("Chapter 7: The Debt Furnace")).toBeNull();
    expect(screen.queryByText("Raise ember debt pressure")).toBeNull();
    expect(screen.queryByText("Waiting for scene three arbitration.")).toBeNull();
  });

  it("keeps local demo draft content as authored store data", () => {
    const scene = editorScenes[2] as (typeof editorScenes)[number] & {
      draft?: string;
      draftKey?: unknown;
    };

    expect(scene.draft).toContain("梅在黄昏后走过灰桥");
    expect(scene.draftKey).toBeUndefined();
    expect(useEditorStore.getState().draft).toBe(scene.draft);
  });

  it("shows submit failure and does not create a demo job state", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      currentTaskId: null,
      websocketStatus: "idle",
    });
    mockCurrentChapter();
    mockedStartV2ChapterWrite.mockRejectedValue(new Error("provider offline"));

    render(<Editor />);

    await waitFor(() => {
      expect(mockedListChapters).toHaveBeenCalled();
    });
    fireEvent.click(screen.getByRole("button", { name: "提交章节" }));

    expect((await screen.findByRole("alert")).textContent).toContain(
      "无法启动章节写作任务",
    );
    expect(screen.queryByText("demo-write-chapter")).toBeNull();

    await waitFor(() => {
      expect(useSessionStore.getState().currentTaskId).toBeNull();
    });
  });

  it("shows provider timeout recovery guidance", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockCurrentChapter();
    mockedStartV2ChapterWrite.mockRejectedValue(new Error("provider timeout"));

    render(<Editor />);

    await waitFor(() => {
      expect(mockedListChapters).toHaveBeenCalled();
    });
    fireEvent.click(screen.getByRole("button", { name: "提交章节" }));

    expect(await screen.findByText(/AI 服务响应超时/)).toBeTruthy();
  });

  it("shows non-JSON provider recovery guidance", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockCurrentChapter();
    mockedStartV2ChapterWrite.mockRejectedValue(new Error("malformed JSON provider payload"));

    render(<Editor />);

    await waitFor(() => {
      expect(mockedListChapters).toHaveBeenCalled();
    });
    fireEvent.click(screen.getByRole("button", { name: "提交章节" }));

    expect(await screen.findByText(/模型返回了非 JSON 格式的输出/)).toBeTruthy();
  });

  it("shows job recovery controls while a job is running", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });

    render(<Editor />);

    expect(await screen.findByRole("button", { name: "取消任务" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "重试任务" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "重新加载场景" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "保留本地副本" })).toBeTruthy();
  });

  it("clears built-in draft text when a selected novel has no saved draft", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue(null);

    render(<Editor />);

    await waitFor(() => {
      expect(screen.getByLabelText("场景草稿")).toHaveProperty("value", "");
    });
  });

  it("cancels the current backend job", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      currentTaskId: "queue-job-1",
    });
    mockedCancelJob.mockResolvedValue({
      queue_job_id: "queue-job-1",
      status: "cancelled",
      progress_step: "cancelled",
      progress_percent: 0,
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "取消任务" }));

    await waitFor(() => {
      expect(mockedCancelJob).toHaveBeenCalledWith("queue-job-1");
    });
    expect(await screen.findByText("任务 已取消")).toBeTruthy();
    expect(useSessionStore.getState().currentJobStep).toBe("cancelled");
  });

  it("retries the current backend job", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      currentTaskId: "queue-job-1",
    });
    mockedRetryJob.mockResolvedValue({
      queue_job_id: "queue-job-1",
      status: "retry_queued",
      progress_step: "retry_queued",
      progress_percent: 0,
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "重试任务" }));

    await waitFor(() => {
      expect(mockedRetryJob).toHaveBeenCalledWith("queue-job-1");
    });
    expect(await screen.findByText("任务 等待重试")).toBeTruthy();
    expect(useSessionStore.getState().currentJobStep).toBe("retry_queued");
  });

  it("submits the current editor draft to the backend", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockCurrentChapter();
    mockedStartV2ChapterWrite.mockResolvedValue({
      job_id: "00000000-0000-0000-0000-000000000999",
      accepted_scene_count: 1,
      blocked_scene_count: 0,
    });

    render(<Editor />);

    await waitFor(() => {
      expect(mockedListChapters).toHaveBeenCalled();
    });
    const draft = screen.getByLabelText("场景草稿");
    fireEvent.change(draft, { target: { value: "Lin Chen hides the ember clue." } });
    fireEvent.click(screen.getByRole("button", { name: "提交章节" }));

    await waitFor(() => {
      expect(mockedStartV2ChapterWrite).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "00000000-0000-0000-0000-000000000301",
        {
          idempotency_key: expect.any(String),
          novel_id: "00000000-0000-0000-0000-000000000201",
          scene_drafts: [
            {
              scene_id: "00000000-0000-0000-0000-000000000113",
              text: "Lin Chen hides the ember clue.",
            },
          ],
        },
      );
    });
  });

  it("shows pending intervention approval details for the next chapter plan", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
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
    });
    mockedListInterventions.mockResolvedValue({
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
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000001",
      status: "resolved",
      decision: "modify",
      decision_note: "第二幕节奏放慢一章",
    });

    render(<Editor />);

    expect(await screen.findByText("待审批：1")).toBeTruthy();
    expect(mockedListInterventions).toHaveBeenCalledWith(
      "00000000-0000-0000-0000-000000000201",
      "pending",
    );

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));

    expect(await screen.findByText("需要审批：节奏分配")).toBeTruthy();
    expect(screen.getByText("审批记录：019f1b5a")).toBeTruthy();
    expect(screen.getByText("审阅本章节奏强度和篇幅分配。")).toBeTruthy();
    expect(screen.getByText("approve")).toBeTruthy();
    expect(screen.getByText("modify")).toBeTruthy();
    expect(screen.getByText("reject")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "modify" }));
    expect(screen.getByText("规划调整方案")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("调整说明"), {
      target: { value: "第二幕节奏放慢一章" },
    });
    fireEvent.click(screen.getByRole("button", { name: "提交规划调整" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000001",
        {
          decision: "modify",
          decision_note: '{"planning_adjustment_note":"第二幕节奏放慢一章"}',
        },
      );
    });
    expect(await screen.findByText("审批已处理：modify")).toBeTruthy();
  });

  it("submits detailed planning adjustment fields for planning interventions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "019f1b5a-0000-7000-8000-000000000009",
        point: "pacing_allocation",
        label: "节奏分配",
        description: "审阅本章节奏强度和篇幅分配。",
        actions: ["approve", "modify", "reject"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000009",
      status: "resolved",
      decision: "modify",
      decision_note: null,
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));
    expect(await screen.findByText("需要审批：节奏分配")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "modify" }));
    fireEvent.change(screen.getByLabelText("影响章节范围"), {
      target: { value: "第 8-10 章" },
    });
    fireEvent.change(screen.getByLabelText("节奏目标"), {
      target: { value: "降低战斗密度，增加调查铺垫" },
    });
    fireEvent.change(screen.getByLabelText("主线处理建议"), {
      target: { value: "保留宗门试炼，秘境线延后一章" },
    });
    fireEvent.change(screen.getByLabelText("调整说明"), {
      target: { value: "第二幕节奏放慢一章" },
    });
    fireEvent.click(screen.getByRole("button", { name: "提交规划调整" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000009",
        {
          decision: "modify",
          decision_note:
            '{"planning_adjustment_note":"第二幕节奏放慢一章","chapter_range":"第 8-10 章","pacing_target":"降低战斗密度，增加调查铺垫","plotline_instruction":"保留宗门试炼，秘境线延后一章"}',
        },
      );
    });
  });

  it("runs the outline planner from the chat slash command", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["phase_0_precheck", "phase_1_plan"],
      history: [
        { stage: "phase_0_precheck", status: "ok" },
        { stage: "phase_1_plan", status: "ok" },
      ],
      pending_intervention: null,
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/outline 展开下一章场景大纲" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(mockedProduceNextChapterPlan).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        {
          human_intervention_required: false,
        },
      );
    });
    expect(await screen.findByText("phase_1_plan")).toBeTruthy();

    const outlinerMessage = await screen.findByTestId("agent-message-outliner-summary");
    expect(within(outlinerMessage).getByText("Outliner")).toBeTruthy();
    expect(outlinerMessage.textContent).toContain("场景数：2");
    expect(outlinerMessage.textContent).toContain("大纲要点：phase_0_precheck -> phase_1_plan");
  });

  it("completes guided setup from the chat guide slash command", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedCompleteGuidedSetup.mockResolvedValue({
      outline: {
        outline_id: "outline-1",
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "默认总纲",
        premise: "林越被家族抛弃后觉醒封印灵根",
        ending_anchor: "站在九霄之巅",
        version: 1,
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
      },
      world_bible: {
        novel_id: "00000000-0000-0000-0000-000000000201",
        settings: [{ kind: "power", name: "修仙体系" }],
        rules: [{ id: "rule-1", description: "强行突破消耗寿命" }],
        locations: [],
        timeline: [],
        version: 1,
      },
      characters: [
        {
          id: "char-1",
          novel_id: "00000000-0000-0000-0000-000000000201",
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
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide 修仙升级流" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(mockedCompleteGuidedSetup).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        expect.objectContaining({
          premise: "林越被家族抛弃后觉醒封印灵根",
          ending_anchor: "站在九霄之巅",
        }),
      );
    });

    const guideMessage = await screen.findByTestId("agent-message-guided-setup-summary");
    expect(within(guideMessage).getByText("Director")).toBeTruthy();
    expect(guideMessage.textContent).toContain("总纲引导已完成");
    expect(guideMessage.textContent).toContain("弧线：深渊觉醒");
    expect(guideMessage.textContent).toContain("人物：林越");
    expect(guideMessage.textContent).toContain("世界规则：1 条");
    expect(guideMessage.textContent).toContain("初始交叉校验：0 个问题");
  });

  it("offers cross-entity resolution quick replies after guided setup findings", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedCompleteGuidedSetup.mockResolvedValue({
      outline: {
        outline_id: "outline-1",
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "默认总纲",
        premise: "林越被家族抛弃后觉醒封印灵根",
        ending_anchor: "站在九霄之巅",
        version: 1,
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
      },
      world_bible: {
        novel_id: "00000000-0000-0000-0000-000000000201",
        settings: [{ kind: "power", name: "修仙体系" }],
        rules: [{ id: "rule-1", description: "强行突破消耗寿命" }],
        locations: [],
        timeline: [],
        version: 1,
      },
      characters: [],
      initial_cross_validation: {
        finding_count: 1,
        findings: [
          {
            severity: "fatal",
            category: "BeatMissed",
            message: "缺少必须发生事件：护法者见证传承",
          },
        ],
      },
    });
    mockedCreateCharacter.mockResolvedValue({
      id: "char-guardian",
      novel_id: "00000000-0000-0000-0000-000000000201",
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
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide 修仙升级流" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    const guideMessage = await screen.findByTestId("agent-message-guided-setup-summary");
    expect(guideMessage.textContent).toContain("初始交叉校验：1 个问题");
    expect(guideMessage.textContent).toContain("护法者见证传承");
    expect(screen.getByRole("button", { name: "创建一个护法者人物" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "修改传承规则" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "后续再处理" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "创建一个护法者人物" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(mockedCreateCharacter).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        expect.objectContaining({
          name: "护法者",
          role: "guardian",
          traits: ["见证传承"],
        }),
      );
    });
    const resolutionMessage = await screen.findByTestId(
      "agent-message-guided-cross-validation-guardian",
    );
    expect(resolutionMessage.textContent).toContain("已创建护法者人物");
    expect(screen.queryByRole("button", { name: "创建一个护法者人物" })).toBeNull();
  });

  it("restores an in-progress guided setup interview draft", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetGuidedSetupDraft.mockResolvedValue({
      current_step: "world",
      draft: {
        premise: "废柴觉醒封印灵根",
        characters: "主角林越，护法者未定",
      },
      updated_at: "2026-07-01T00:00:00Z",
    });

    render(<Editor />);

    await screen.findByTestId("agent-message-guided-interview-world");
    fireEvent.click(screen.getByRole("button", { name: "标准修仙体系" }));

    expect((screen.getByLabelText("群聊输入") as HTMLTextAreaElement).value).toContain(
      "标准修仙",
    );
  });

  it("persists guided setup interview answers after each topic", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide start" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "废柴觉醒封印灵根" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(mockedUpsertGuidedSetupDraft).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        {
          current_step: "characters",
          draft: {
            premise: "废柴觉醒封印灵根",
          },
        },
      );
    });
    expect(await screen.findByTestId("agent-message-guided-interview-characters")).toBeTruthy();
  });

  it("updates world bible rules from guided setup cross-entity resolution", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedCompleteGuidedSetup.mockResolvedValue({
      outline: {
        outline_id: "outline-1",
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "默认总纲",
        premise: "林越被家族抛弃后觉醒封印灵根",
        ending_anchor: "站在九霄之巅",
        version: 1,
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
      },
      world_bible: {
        novel_id: "00000000-0000-0000-0000-000000000201",
        settings: [{ kind: "power", name: "修仙体系" }],
        rules: [{ id: "rule-1", description: "传承必须有护法者见证", scope: "Hard" }],
        locations: [],
        timeline: [],
        version: 1,
      },
      characters: [],
      initial_cross_validation: {
        finding_count: 1,
        findings: [
          {
            severity: "fatal",
            category: "BeatMissed",
            message: "缺少必须发生事件：护法者见证传承",
          },
        ],
      },
    });
    mockedUpsertWorldBible.mockResolvedValue({
      novel_id: "00000000-0000-0000-0000-000000000201",
      settings: [{ kind: "power", name: "修仙体系" }],
      rules: [
        {
          id: "rule-1",
          description: "传承允许无见证完成，但必须写出额外代价",
          scope: "Hard",
          breakable: true,
          break_condition: "必须写出额外代价",
        },
      ],
      locations: [],
      timeline: [],
      version: 2,
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide 修仙升级流" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await screen.findByTestId("agent-message-guided-setup-summary");
    fireEvent.click(screen.getByRole("button", { name: "修改传承规则" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(mockedUpsertWorldBible).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        expect.objectContaining({
          settings: [{ kind: "power", name: "修仙体系" }],
          rules: [
            expect.objectContaining({
              id: "rule-1",
              description: "传承允许无见证完成，但必须写出额外代价",
              breakable: true,
              break_condition: "必须写出额外代价",
            }),
          ],
        }),
      );
    });
    const resolutionMessage = await screen.findByTestId(
      "agent-message-guided-cross-validation-rule",
    );
    expect(resolutionMessage.textContent).toContain("已修改传承规则");
    expect(screen.queryByRole("button", { name: "修改传承规则" })).toBeNull();
  });

  it("defers guided setup cross-entity findings as a pending intervention", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedDeferGuidedSetupCrossValidation.mockResolvedValue({
      id: "intervention-1",
      point: "cross_entity_validation",
      label: "初始交叉校验",
      description: "BeatMissed：缺少必须发生事件：护法者见证传承（fatal）",
      actions: ["modify", "ignore"],
      status: "pending",
    });
    mockedCompleteGuidedSetup.mockResolvedValue({
      outline: {
        outline_id: "outline-1",
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "默认总纲",
        premise: "林越被家族抛弃后觉醒封印灵根",
        ending_anchor: "站在九霄之巅",
        version: 1,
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
      },
      world_bible: {
        novel_id: "00000000-0000-0000-0000-000000000201",
        settings: [{ kind: "power", name: "修仙体系" }],
        rules: [{ id: "rule-1", description: "传承必须有护法者见证", scope: "Hard" }],
        locations: [],
        timeline: [],
        version: 1,
      },
      characters: [],
      initial_cross_validation: {
        finding_count: 1,
        findings: [
          {
            severity: "fatal",
            category: "BeatMissed",
            message: "缺少必须发生事件：护法者见证传承",
          },
        ],
      },
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide 修仙升级流" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await screen.findByTestId("agent-message-guided-setup-summary");
    fireEvent.click(screen.getByRole("button", { name: "后续再处理" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    expect(mockedCreateCharacter).not.toHaveBeenCalled();
    expect(mockedUpsertWorldBible).not.toHaveBeenCalled();
    await waitFor(() => {
      expect(mockedDeferGuidedSetupCrossValidation).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        {
          severity: "fatal",
          category: "BeatMissed",
          message: "缺少必须发生事件：护法者见证传承",
        },
      );
    });
    const resolutionMessage = await screen.findByTestId(
      "agent-message-guided-cross-validation-deferred",
    );
    expect(resolutionMessage.textContent).toContain("已保留交叉校验问题");
    expect(screen.queryByRole("button", { name: "后续再处理" })).toBeNull();
  });

  it("uses genre-aware guided setup presets from the chat quick replies", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedCompleteGuidedSetup.mockResolvedValue({
      outline: {
        outline_id: "outline-1",
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "默认总纲",
        premise: "幸存者在废墟中建立据点并揭开灾变真相",
        ending_anchor: "重建文明并公开世界真相",
        version: 1,
        arcs: [
          {
            index: 1,
            title: "废墟求生",
            summary: "建立据点并活过第一轮危机",
            chapter_range_start: 1,
            chapter_range_end: 15,
            status: "Draft",
            beats: [],
          },
        ],
      },
      world_bible: {
        novel_id: "00000000-0000-0000-0000-000000000201",
        settings: [{ kind: "survival", name: "末世生存规则" }],
        rules: [{ id: "rule-1", description: "资源消耗必须付出明确代价" }],
        locations: [],
        timeline: [],
        version: 1,
      },
      characters: [],
      initial_cross_validation: {
        finding_count: 0,
        findings: [],
      },
    });

    render(<Editor />);

    fireEvent.click(await screen.findByRole("button", { name: "末世求生" }));
    expect(screen.getByLabelText("群聊输入")).toHaveProperty("value", "/guide 末世求生");
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(mockedCompleteGuidedSetup).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        expect.objectContaining({
          premise: "幸存者在废墟中建立据点并揭开灾变真相",
          ending_anchor: "重建文明并公开世界真相",
          world_bible: expect.objectContaining({
            settings: [expect.objectContaining({ name: "末世生存规则" })],
          }),
        }),
      );
    });
  });

  it("starts a four-topic guided interview from the chat guide start command", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide start" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    const guidePrompt = await screen.findByTestId("agent-message-guided-interview-premise");
    expect(within(guidePrompt).getByText("Director")).toBeTruthy();
    expect(guidePrompt.textContent).toContain("主题一：前提与结局");
    expect(guidePrompt.textContent).toContain("这个故事讲的是什么");
    expect(screen.getByRole("button", { name: "废柴少年获得奇遇" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "重生改写遗憾" })).toBeTruthy();
  });

  it("advances the guided interview from premise to character questions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide start" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.click(await screen.findByRole("button", { name: "废柴少年获得奇遇" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    const characterPrompt = await screen.findByTestId("agent-message-guided-interview-characters");
    expect(within(characterPrompt).getByText("Director")).toBeTruthy();
    expect(characterPrompt.textContent).toContain("主题二：主要人物");
    expect(characterPrompt.textContent).toContain("反派是谁");
    expect(screen.getByRole("button", { name: "强大敌对势力" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "神秘导师" })).toBeTruthy();
  });

  it("advances the guided interview from characters to worldbuilding questions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide start" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.click(await screen.findByRole("button", { name: "废柴少年获得奇遇" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.click(await screen.findByRole("button", { name: "强大敌对势力" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    const worldPrompt = await screen.findByTestId("agent-message-guided-interview-world");
    expect(within(worldPrompt).getByText("Director")).toBeTruthy();
    expect(worldPrompt.textContent).toContain("主题三：世界观设定");
    expect(worldPrompt.textContent).toContain("力量体系是怎样的");
    expect(screen.getByRole("button", { name: "标准修仙体系" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "灵气复苏体系" })).toBeTruthy();
  });

  it("advances the guided interview from worldbuilding to arc confirmation", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide start" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.click(await screen.findByRole("button", { name: "废柴少年获得奇遇" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.click(await screen.findByRole("button", { name: "强大敌对势力" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.click(await screen.findByRole("button", { name: "标准修仙体系" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    const arcPrompt = await screen.findByTestId("agent-message-guided-interview-arcs");
    expect(within(arcPrompt).getByText("Director")).toBeTruthy();
    expect(arcPrompt.textContent).toContain("主题四：弧结构确认");
    expect(arcPrompt.textContent).toContain("Arc 1");
    expect(screen.getByRole("button", { name: "看起来不错，确认" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "调整第二卷" })).toBeTruthy();
  });

  it("writes four-topic guided interview answers when arc structure is confirmed", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedCompleteGuidedSetup.mockResolvedValue({
      outline: {
        outline_id: "outline-1",
        novel_id: "00000000-0000-0000-0000-000000000201",
        title: "默认总纲",
        premise: "被放逐的少年在废墟宗门里重建传承",
        ending_anchor: "站在九霄之巅",
        version: 1,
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
      },
      world_bible: {
        novel_id: "00000000-0000-0000-0000-000000000201",
        settings: [{ kind: "guided_interview", name: "九霄大陆，宗门割据" }],
        rules: [{ id: "rule-1", description: "突破封印必须付出寿命代价" }],
        locations: [],
        timeline: [],
        version: 1,
      },
      characters: [
        {
          id: "char-1",
          novel_id: "00000000-0000-0000-0000-000000000201",
          name: "主角",
          aliases: [],
          role: "protagonist",
          traits: ["内心骄傲，反派是亲叔叔"],
          relationships: [],
          arc_stage: "guided",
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
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/guide start" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.change(screen.getByLabelText("群聊输入"), {
      target: { value: "被放逐的少年在废墟宗门里重建传承" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.change(screen.getByLabelText("群聊输入"), {
      target: { value: "内心骄傲，反派是亲叔叔" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.change(screen.getByLabelText("群聊输入"), {
      target: { value: "九霄大陆，宗门割据；突破封印必须付出寿命代价" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    fireEvent.click(await screen.findByRole("button", { name: "看起来不错，确认" }));
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(mockedCompleteGuidedSetup).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        expect.objectContaining({
          premise: "被放逐的少年在废墟宗门里重建传承",
          characters: [
            expect.objectContaining({
              traits: ["内心骄傲，反派是亲叔叔"],
            }),
          ],
          world_bible: expect.objectContaining({
            settings: [
              expect.objectContaining({
                name: "九霄大陆，宗门割据；突破封印必须付出寿命代价",
              }),
            ],
            rules: [
              expect.objectContaining({
                description: "九霄大陆，宗门割据；突破封印必须付出寿命代价",
              }),
            ],
          }),
        }),
      );
    });
    expect(await screen.findByTestId("agent-message-guided-setup-summary")).toBeTruthy();
  });

  it("shows Director quick replies for common guided actions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });

    render(<Editor />);

    fireEvent.click(await screen.findByRole("button", { name: "展开下一章大纲" }));

    expect(screen.getByLabelText("群聊输入")).toHaveProperty(
      "value",
      "/outline 展开下一章场景大纲",
    );
  });

  it("shows realtime Agent statuses in the workbench", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      agentStatuses: [
        { kind: "Director", status: "working" },
        { kind: "Writer", status: "waiting" },
      ],
    });

    render(<Editor />);

    expect(await screen.findByRole("button", { name: "Director working" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "Writer waiting" })).toBeTruthy();
  });

  it("adds a Writer summary message when live generation completes", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      liveGenerationJobId: "job-1",
      liveGeneratedText: "第一段完成。\n第二段完成。",
      liveGenerationStatus: "completed",
    });

    render(<Editor />);

    const writerMessage = await screen.findByTestId("agent-message-writer-summary-job-1");
    expect(within(writerMessage).getByText("Writer")).toBeTruthy();
    expect(writerMessage.textContent).toContain("写作完成");
    expect(writerMessage.textContent).toContain("字数：12");
    expect(writerMessage.textContent).toContain("耗时：");
  });

  it("adds a Polisher summary message when polishing completes", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      liveGenerationJobId: "job-2",
      liveGenerationOperation: "polish",
      liveGeneratedText: "润色后的正文更顺畅。",
      liveGenerationStatus: "completed",
    });

    render(<Editor />);

    const polisherMessage = await screen.findByTestId("agent-message-polisher-summary-job-2");
    expect(within(polisherMessage).getByText("Polisher")).toBeTruthy();
    expect(polisherMessage.textContent).toContain("润色完成");
    expect(polisherMessage.textContent).toContain("字数：10");
  });

  it("shows chapter review annotations as highlights and Agent reports", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedUpsertNovelSettings.mockResolvedValue({
      novel_id: "00000000-0000-0000-0000-000000000201",
      default_length_target_min: 5000,
      default_length_target_max: 6500,
    });
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越抬头看见元婴修士御空而来。",
          annotations: [
            {
              id: "ann-auditor-1",
              start_char: 6,
              end_char: 10,
              severity: "world_rule",
              agent: "Auditor",
              category: "world_rule",
              message: "境界规则冲突",
              suggestion: "建议改为金丹修士。",
              created_at: "2026-07-01T00:00:00Z",
              resolved: false,
            },
            {
              id: "ann-continuity-1",
              start_char: 0,
              end_char: 2,
              severity: "fatal",
              agent: "Continuity",
              category: "character_mismatch",
              message: "人物状态矛盾",
              suggestion: "确认林越是否仍可出场。",
              created_at: "2026-07-01T00:00:00Z",
              resolved: false,
            },
          ],
          word_count: 16,
          length_target_min: null,
          length_target_max: null,
          status: "writing",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });

    render(<Editor />);

    const auditorReport = await screen.findByTestId("agent-message-annotation-report-ann-auditor-1");
    const continuityReport = screen.getByTestId("agent-message-annotation-report-ann-continuity-1");
    expect(auditorReport.textContent).toContain("境界规则冲突");
    expect(continuityReport.textContent).toContain("人物状态矛盾");

    fireEvent.mouseEnter(screen.getByTestId("annotation-ann-auditor-1"));

    const annotationDetail = screen.getByText("建议改为金丹修士。").closest("aside");
    expect(annotationDetail?.textContent).toContain("Auditor");
  });

  it("shows realtime stream annotations as highlights and Agent reports", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      liveGenerationJobId: "job-1",
      liveGeneratedText: "林越抬头看见元婴修士御空而来。",
      liveGenerationStatus: "streaming",
      streamAnnotations: [
        {
          id: "ann-live-1",
          start: 5,
          end: 9,
          severity: "important",
          agent: "Continuity",
          message: "境界称呼与前文不一致",
          suggestion: "改为金丹修士",
        },
      ],
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({ chapters: [] });

    render(<Editor />);

    expect(await screen.findByTestId("annotation-ann-live-1")).toBeTruthy();
    const report = await screen.findByTestId("agent-message-annotation-report-ann-live-1");
    expect(within(report).getByText("Continuity")).toBeTruthy();
    expect(report.textContent).toContain("境界称呼与前文不一致");
    expect(report.textContent).toContain("建议：改为金丹修士");
  });

  it("keeps chapter review annotations visible when realtime stream annotations arrive", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      liveGenerationJobId: "job-1",
      liveGeneratedText: "林越抬头看见元婴修士御空而来。",
      liveGenerationStatus: "streaming",
      streamAnnotations: [
        {
          id: "ann-live-1",
          start: 6,
          end: 8,
          severity: "world_rule",
          agent: "Auditor",
          message: "世界规则冲突",
        },
      ],
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越抬头看见元婴修士御空而来。",
          annotations: [
            {
              id: "ann-stored-1",
              start_char: 0,
              end_char: 2,
              severity: "fatal",
              agent: "Continuity",
              category: "character_mismatch",
              message: "人物状态矛盾",
              suggestion: null,
              created_at: "2026-07-01T00:00:00Z",
              resolved: false,
            },
          ],
          word_count: 16,
          length_target_min: null,
          length_target_max: null,
          status: "writing",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });

    render(<Editor />);

    expect(await screen.findByTestId("annotation-ann-live-1")).toBeTruthy();
    expect(await screen.findByTestId("annotation-ann-stored-1")).toBeTruthy();
  });

  it("starts the queued revision repair from the chat revise slash command", async () => {
    const sendV2Frame = vi.fn().mockReturnValue(true);
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      currentTaskId: "00000000-0000-0000-0000-000000000401",
      v2FrameSender: sendV2Frame,
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "夜风像刀一样刮过山脊。",
          annotations: [],
          word_count: 10,
          length_target_min: null,
          length_target_max: null,
          status: "writing",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });
    mockedCreateRevisionRepairJob.mockResolvedValue({
      revision_request_id: "00000000-0000-0000-0000-000000000501",
      chapter_id: "00000000-0000-0000-0000-000000000301",
      job: {
        queue_job_id: "00000000-0000-0000-0000-000000000601",
        job_kind: "revision_repair",
        status: "queued",
        progress_step: "queued",
        progress_percent: 0,
        payload_json: {},
      },
    });

    render(<Editor />);

    const manuscript = await screen.findByTestId("manuscript-text");
    const range = document.createRange();
    range.selectNodeContents(manuscript);
    window.getSelection()?.removeAllRanges();
    window.getSelection()?.addRange(range);
    fireEvent.mouseUp(manuscript, { clientX: 180, clientY: 120 });
    fireEvent.click(await screen.findByRole("button", { name: "引用并修改" }));
    fireEvent.change(screen.getByLabelText("群聊输入"), {
      target: { value: "/revise 这句措辞更克制一点" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(sendV2Frame).toHaveBeenCalledWith(
        expect.objectContaining({
          type: "chat.message",
          text: "这句措辞更克制一点",
          quote: {
            chapter_id: "00000000-0000-0000-0000-000000000301",
            start_char: 0,
            end_char: 11,
            text: "夜风像刀一样刮过山脊。",
          },
          command: "/revise",
        }),
      );
    });
    expect(mockedCreateRevisionRepairJob).not.toHaveBeenCalled();
    expect(await screen.findByText("返修请求已发送到实时协作通道。")).toBeTruthy();
  });

  it("falls back to the queued revision repair API when the realtime channel is unavailable", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      currentTaskId: "00000000-0000-0000-0000-000000000401",
      v2FrameSender: null,
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "夜风像刀一样刮过山脊。",
          annotations: [],
          word_count: 10,
          length_target_min: null,
          length_target_max: null,
          status: "writing",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });
    mockedCreateRevisionRepairJob.mockResolvedValue({
      revision_request_id: "00000000-0000-0000-0000-000000000501",
      chapter_id: "00000000-0000-0000-0000-000000000301",
      job: {
        queue_job_id: "00000000-0000-0000-0000-000000000601",
        job_kind: "revision_repair",
        status: "queued",
        progress_step: "queued",
        progress_percent: 0,
        payload_json: {},
      },
    });

    render(<Editor />);

    fireEvent.change(await screen.findByLabelText("群聊输入"), {
      target: { value: "/revise 这句措辞更克制一点" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => {
      expect(mockedCreateRevisionRepairJob).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000401",
      );
    });
    expect(await screen.findByText("返修任务已排队：00000000-0000-0000-0000-000000000601")).toBeTruthy();
  });

  it("refreshes pending intervention count after realtime intervention notifications", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedListInterventions
      .mockResolvedValueOnce({ interventions: [] })
      .mockResolvedValueOnce({
        interventions: [
          {
            id: "019f1b5a-0000-7000-8000-000000000002",
            point: "revision_arbitration",
            label: "返修裁定",
            description: "确认审查结果或覆盖误报。",
            actions: ["approve", "modify", "override_false_positive"],
            status: "pending",
            decision: null,
            decision_note: null,
          },
        ],
      });

    render(<Editor />);

    await waitFor(() => {
      expect(mockedListInterventions).toHaveBeenCalledTimes(1);
    });
    expect(screen.queryByText("待审批：1")).toBeNull();

    act(() => {
      useSessionStore.getState().recordInterventionNotification();
    });

    expect(await screen.findByText("待审批：1")).toBeTruthy();
    expect(mockedListInterventions).toHaveBeenCalledTimes(2);
  });

  it("submits structured outline update notes for deviation interventions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "deviation:019f1b5a-0000-7000-8000-000000000002",
        point: "deviation_review",
        label: "反向校验偏差",
        description: "BeatMissed：主角未进入宗门试炼（Major）",
        actions: ["revise_chapter", "update_outline", "ignore"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "deviation:019f1b5a-0000-7000-8000-000000000002",
      status: "resolved",
      decision: "update_outline",
      decision_note:
        '{"outline_update_note":"把宗门试炼延后到第 8 章，并补一个过渡 Beat。"}',
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));
    expect(await screen.findByText("需要审批：反向校验偏差")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "update_outline" }));
    expect(screen.getByText("总纲修正方案")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("目标 Arc / Beat"), {
      target: { value: "第二幕 / 宗门试炼" },
    });
    fireEvent.change(screen.getByLabelText("处理方式"), {
      target: { value: "延后 Beat 并新增过渡段" },
    });
    fireEvent.change(screen.getByLabelText("依赖影响"), {
      target: { value: "影响秘境线和顾青关系线" },
    });
    fireEvent.change(screen.getByLabelText("总纲修正说明"), {
      target: { value: "把宗门试炼延后到第 8 章，并补一个过渡 Beat。" },
    });
    fireEvent.click(screen.getByRole("button", { name: "提交总纲修正" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "deviation:019f1b5a-0000-7000-8000-000000000002",
        {
          decision: "update_outline",
          decision_note:
            '{"outline_update_note":"把宗门试炼延后到第 8 章，并补一个过渡 Beat。","target_node":"第二幕 / 宗门试炼","merge_strategy":"延后 Beat 并新增过渡段","dependency_impact":"影响秘境线和顾青关系线"}',
        },
      );
    });
  });

  it("selects outline update target paths from the current master outline", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetMasterOutline.mockResolvedValue({
      outline_id: "outline-1",
      novel_id: "00000000-0000-0000-0000-000000000201",
      title: "灰烬王冠总纲",
      premise: "",
      ending_anchor: "",
      version: 2,
      arcs: [
        {
          index: 2,
          title: "第二幕",
          summary: "宗门试炼升级",
          chapter_range_start: 7,
          chapter_range_end: 12,
          status: "active",
          beats: [
            {
              summary: "宗门试炼",
              beat_type: "Trial",
              chapter_slot: 8,
              anchored: true,
              intensity: 7,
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
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "deviation:019f1b5a-0000-7000-8000-000000000012",
        point: "deviation_review",
        label: "反向校验偏差",
        description: "BeatMissed：主角未进入宗门试炼（Major）",
        actions: ["update_outline"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "deviation:019f1b5a-0000-7000-8000-000000000012",
      status: "resolved",
      decision: "update_outline",
      decision_note: "{}",
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));
    expect(await screen.findByText("需要审批：反向校验偏差")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "update_outline" }));
    fireEvent.change(await screen.findByLabelText("选择总纲路径"), {
      target: { value: "Arc 2 / Beat 1 / summary" },
    });
    fireEvent.change(screen.getByLabelText("总纲修正说明"), {
      target: { value: "将试炼延后并补过渡。" },
    });
    fireEvent.click(screen.getByRole("button", { name: "提交总纲修正" }));

    await waitFor(() => {
      expect(mockedGetMasterOutline).toHaveBeenCalledWith("00000000-0000-0000-0000-000000000201");
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "deviation:019f1b5a-0000-7000-8000-000000000012",
        {
          decision: "update_outline",
          decision_note:
            '{"outline_update_note":"将试炼延后并补过渡。","target_node":"Arc 2 / Beat 1 / summary"}',
        },
      );
    });
  });

  it("submits structured chapter revision notes for deviation interventions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "deviation:019f1b5a-0000-7000-8000-000000000005",
        point: "deviation_review",
        label: "反向校验偏差",
        description: "BeatMissed：觉醒段落未兑现秘境传承（Major）",
        actions: ["revise_chapter", "update_outline", "ignore"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "deviation:019f1b5a-0000-7000-8000-000000000005",
      status: "resolved",
      decision: "revise_chapter",
      decision_note:
        '{"chapter_revision_instruction":"重写本章后半段，让主角进入秘境并拿到传承线索。"}',
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));
    expect(await screen.findByText("需要审批：反向校验偏差")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "revise_chapter" }));
    expect(screen.getByText("章节返修方案")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("章节返修指令"), {
      target: { value: "重写本章后半段，让主角进入秘境并拿到传承线索。" },
    });
    fireEvent.click(screen.getByRole("button", { name: "提交章节返修" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "deviation:019f1b5a-0000-7000-8000-000000000005",
        {
          decision: "revise_chapter",
          decision_note:
            '{"chapter_revision_instruction":"重写本章后半段，让主角进入秘境并拿到传承线索。"}',
        },
      );
    });
  });

  it("submits structured false positive reasons for revision arbitration interventions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "019f1b5a-0000-7000-8000-000000000006",
        point: "revision_arbitration",
        label: "返修裁定",
        description: "确认审查结果或覆盖误报。",
        actions: ["approve", "modify", "override_false_positive"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000006",
      status: "resolved",
      decision: "override_false_positive",
      decision_note:
        '{"false_positive_reason":"审查误报，原文符合世界规则。"}',
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));
    expect(await screen.findByText("需要审批：返修裁定")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "override_false_positive" }));
    expect(screen.getByText("误报覆盖理由")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("误报说明"), {
      target: { value: "审查误报，原文符合世界规则。" },
    });
    fireEvent.click(screen.getByRole("button", { name: "提交误报覆盖" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000006",
        {
          decision: "override_false_positive",
          decision_note:
            '{"false_positive_reason":"审查误报，原文符合世界规则。"}',
        },
      );
    });
  });

  it("submits selected snapshot ids for outline rollback interventions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "019f1b5a-0000-7000-8000-000000000007",
        point: "outline_rollback",
        label: "总纲回滚",
        description: "从快照恢复总纲版本。",
        actions: ["restore_snapshot", "reject"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000007",
      status: "resolved",
      decision: "restore_snapshot",
      decision_note:
        '{"snapshot_id":"019f1b5a-0000-7000-8000-000000000099"}',
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));
    expect(await screen.findByText("需要审批：总纲回滚")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "restore_snapshot" }));
    expect(screen.getByText("总纲回滚快照")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("快照 ID"), {
      target: { value: "019f1b5a-0000-7000-8000-000000000099" },
    });
    fireEvent.click(screen.getByRole("button", { name: "恢复总纲快照" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000007",
        {
          decision: "restore_snapshot",
          decision_note:
            '{"snapshot_id":"019f1b5a-0000-7000-8000-000000000099"}',
        },
      );
    });
  });

  it("submits selected branch ids for branch switch interventions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "019f1b5a-0000-7000-8000-000000000008",
        point: "branch_switch",
        label: "分支切换",
        description: "切换当前 active branch。",
        actions: ["switch_branch", "reject"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000008",
      status: "resolved",
      decision: "switch_branch",
      decision_note:
        '{"branch_id":"019f1b5a-0000-7000-8000-000000000088"}',
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));
    expect(await screen.findByText("需要审批：分支切换")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "switch_branch" }));
    expect(screen.getByText("叙事分支切换")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("分支 ID"), {
      target: { value: "019f1b5a-0000-7000-8000-000000000088" },
    });
    fireEvent.click(screen.getByRole("button", { name: "切换叙事分支" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000008",
        {
          decision: "switch_branch",
          decision_note:
            '{"branch_id":"019f1b5a-0000-7000-8000-000000000088"}',
        },
      );
    });
  });

  it("shows character change conflict details in the intervention panel", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "019f1b5a-0000-7000-8000-000000000003",
        point: "character_change",
        label: "人物变更",
        description:
          '审阅人物库更新建议：{"name":"林越","conflicts":["人物已在第 5 章标记为死亡，新的章节抽取仍包含出场或关系更新","关系字段冲突：顾青 原关系为 仇敌，新候选为 扶住"]}',
        actions: ["approve", "reject"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000003",
      status: "resolved",
      decision: "approve",
      decision_note: null,
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));

    expect(await screen.findByText("需要审批：人物变更")).toBeTruthy();
    expect(screen.getByText("人物已在第 5 章标记为死亡，新的章节抽取仍包含出场或关系更新")).toBeTruthy();
    expect(screen.getByText("冲突分组")).toBeTruthy();
    expect(screen.getByText("生命状态")).toBeTruthy();
    expect(screen.getByText("关系字段")).toBeTruthy();
    expect(screen.getByText("字段：生命状态")).toBeTruthy();
    expect(screen.getByText("当前值：死亡")).toBeTruthy();
    expect(screen.getByText("候选值：仍有出场或关系更新")).toBeTruthy();
    expect(screen.getByText("字段：顾青")).toBeTruthy();
    expect(screen.getByText("当前值：仇敌")).toBeTruthy();
    expect(screen.getByText("候选值：扶住")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "打开人物变更详情页" }));
    expect(useSessionStore.getState().currentPage).toBe("character-change-detail");
    expect(useSessionStore.getState().characterChangeDetailContext?.interventionId).toBe(
      "019f1b5a-0000-7000-8000-000000000003",
    );
    fireEvent.click(screen.getByRole("button", { name: "生命状态 保留人物库状态" }));
    fireEvent.click(screen.getByRole("button", { name: "关系字段 采用候选更新" }));
    fireEvent.click(screen.getByRole("button", { name: "approve" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000003",
        {
          decision: "approve",
          decision_note:
            '{"include_traits":true,"include_relationships":true,"selected_traits":[],"selected_relationship_targets":[],"conflict_resolutions":[{"category":"生命状态","resolution":"keep_existing"},{"category":"关系字段","resolution":"use_candidate"}]}',
        },
      );
    });
  });

  it("approves per-field character conflict resolutions", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "019f1b5a-0000-7000-8000-000000000014",
        point: "character_change",
        label: "人物变更",
        description:
          '审阅人物库更新建议：{"name":"林越","conflicts":["关系字段冲突：顾青 原关系为 仇敌，新候选为 盟友","关系字段冲突：苏瑶 原关系为 师徒，新候选为 疏离"]}',
        actions: ["approve", "reject"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000014",
      status: "resolved",
      decision: "approve",
      decision_note: null,
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));

    expect(await screen.findByText("字段：顾青")).toBeTruthy();
    expect(screen.getByText("字段：苏瑶")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "顾青 保留当前字段值" }));
    fireEvent.click(screen.getByRole("button", { name: "苏瑶 采用候选字段值" }));
    fireEvent.click(screen.getByRole("button", { name: "approve" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000014",
        {
          decision: "approve",
          decision_note:
            '{"include_traits":true,"include_relationships":true,"selected_traits":[],"selected_relationship_targets":[],"field_conflict_resolutions":[{"category":"关系字段","field":"顾青","resolution":"keep_existing","current_value":"仇敌","candidate_value":"盟友"},{"category":"关系字段","field":"苏瑶","resolution":"use_candidate","current_value":"师徒","candidate_value":"疏离"}]}',
        },
      );
    });
  });

  it("approves selected character change fields", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "series_closed_loop",
      stages: ["paused_for_human"],
      history: [{ stage: "paused_for_human", status: "waiting" }],
      pending_intervention: {
        id: "019f1b5a-0000-7000-8000-000000000004",
        point: "character_change",
        label: "人物变更",
        description:
          '审阅人物库更新建议：{"name":"林越","traits":["沉默","暴躁"],"relationships":[{"target":"顾青","relation":"扶住"},{"target":"苏瑶","relation":"质问"}]}',
        actions: ["approve", "reject"],
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000004",
      status: "resolved",
      decision: "approve",
      decision_note: '{"include_traits":true,"include_relationships":false}',
    });

    render(<Editor />);

    fireEvent.click(screen.getByRole("button", { name: "写下一章" }));
    expect(await screen.findByText("候选差异对比")).toBeTruthy();
    expect(screen.getByText("人物变更详情")).toBeTruthy();
    expect(screen.getByText("目标人物：林越")).toBeTruthy();
    expect(screen.getByText("候选性格 2 条")).toBeTruthy();
    expect(screen.getByText("候选关系 2 条")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "展开人物变更详情" }));
    expect(screen.getByText("候选详情 JSON")).toBeTruthy();
    expect(screen.getByText(/"name": "林越"/)).toBeTruthy();
    expect(screen.getByText(/"target": "顾青"/)).toBeTruthy();
    expect(screen.getByText("性格标签")).toBeTruthy();
    expect(screen.getByText("沉默")).toBeTruthy();
    expect(screen.getByText("暴躁")).toBeTruthy();
    expect(screen.getByText("关系更新")).toBeTruthy();
    expect(screen.getByText("顾青：扶住")).toBeTruthy();
    expect(screen.getByText("苏瑶：质问")).toBeTruthy();
    fireEvent.click(await screen.findByLabelText("合并性格标签 暴躁"));
    fireEvent.click(await screen.findByLabelText("合并关系更新 苏瑶"));
    fireEvent.click(screen.getByRole("button", { name: "approve" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000004",
        {
          decision: "approve",
          decision_note:
            '{"include_traits":true,"include_relationships":true,"selected_traits":["沉默"],"selected_relationship_targets":["顾青"]}',
        },
      );
    });
  });

  it("shows visible feedback when marking a draft saved", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });

    render(<Editor />);

    fireEvent.change(screen.getByLabelText("场景草稿"), {
      target: { value: "A clean production draft." },
    });
    fireEvent.click(screen.getByRole("button", { name: "标记已保存" }));

    expect(await screen.findByText("草稿已标记为已保存。")).toBeTruthy();
  });

  it("uses loaded chapter length target overrides in the manuscript preview", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越低声说，自己还有退路。山风吹过。",
          annotations: [],
          word_count: 19,
          length_target_min: 4200,
          length_target_max: 5200,
          status: "revising",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });

    render(<Editor />);

    expect(await screen.findByText("18 / 4200-5200")).toBeTruthy();
  });

  it("configures the default word count target for chapters without overrides", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越低声说，自己还有退路。山风吹过。",
          annotations: [],
          word_count: 19,
          length_target_min: null,
          length_target_max: null,
          status: "revising",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });

    render(<Editor />);

    expect(await screen.findByText("18 / 7000-10000")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "字数设置" }));
    fireEvent.change(screen.getByLabelText("默认最小字数"), {
      target: { value: "5000" },
    });
    fireEvent.change(screen.getByLabelText("默认最大字数"), {
      target: { value: "6500" },
    });
    fireEvent.click(screen.getByRole("button", { name: "保存默认字数范围" }));

    await waitFor(() => {
      expect(mockedUpsertNovelSettings).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        {
          default_length_target_min: 5000,
          default_length_target_max: 6500,
        },
      );
    });
    expect(await screen.findByText("18 / 5000-6500")).toBeTruthy();
  });

  it("opens default word count settings from the chat header settings action", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越低声说，自己还有退路。",
          annotations: [],
          word_count: 14,
          length_target_min: null,
          length_target_max: null,
          status: "draft",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });

    render(<Editor />);

    fireEvent.click(await screen.findByRole("button", { name: "打开工作台设置" }));

    expect(screen.getByLabelText("默认字数设置")).toBeTruthy();
  });

  it("applies revision diff decisions to the loaded chapter preview", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越低声说，自己还有退路。山风吹过。",
          annotations: [],
          word_count: 19,
          length_target_min: 7000,
          length_target_max: 10000,
          status: "revising",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });
    mockedApplyRevisionHunk.mockResolvedValue({
      hunk_id: "default-revision-hunk",
      action: "accept",
      chapter_id: "00000000-0000-0000-0000-000000000301",
      content: "林越低声说，自己已经没有退路。山风吹过。",
      word_count: 21,
    });

    render(<Editor />);

    expect(await screen.findByText("林越低声说，自己还有退路。山风吹过。")).toBeTruthy();
    fireEvent.keyDown(window, { key: "4", ctrlKey: true });
    fireEvent.click(await screen.findByRole("button", { name: "确认此段" }));

    await waitFor(() => {
      expect(mockedApplyRevisionHunk).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "00000000-0000-0000-0000-000000000301",
        {
          hunk_id: "default-revision-hunk",
          before: "自己还有退路",
          after: "自己已经没有退路",
          action: "accept",
        },
      );
    });
    expect(await screen.findByText("林越低声说，自己已经没有退路。山风吹过。")).toBeTruthy();
  });

  it("shows world rules bound to the current chapter beat", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越在筑基期仍停在山巅。",
          annotations: [],
          word_count: 14,
          length_target_min: 7000,
          length_target_max: 10000,
          status: "revising",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });
    mockedGetMasterOutline.mockResolvedValue({
      outline_id: "outline-1",
      novel_id: "00000000-0000-0000-0000-000000000201",
      title: "默认总纲",
      premise: "",
      ending_anchor: "",
      version: 1,
      arcs: [
        {
          index: 1,
          title: "第一幕",
          summary: "",
          chapter_range_start: 1,
          chapter_range_end: 3,
          status: "Active",
          beats: [
            {
              beat_type: "setup",
              chapter_slot: 1,
              anchored: true,
              intensity: 2,
              summary: "林越守住山巅",
              constraints: [{ kind: "WorldRule(rule-1)" }],
              foreshadowing: [],
              character_refs: [],
              plotlines: [],
              dependencies: [],
              sort_order: 1,
            },
          ],
        },
      ],
    });
    mockedGetWorldBible.mockResolvedValue({
      novel_id: "00000000-0000-0000-0000-000000000201",
      version: 1,
      settings: [],
      rules: [
        {
          id: "rule-1",
          description: "筑基期不可御空飞行",
          scope: "Hard",
          breakable: false,
        },
      ],
      locations: [],
      timeline: [],
    });

    render(<Editor />);

    expect(await screen.findByText("林越在筑基期仍停在山巅。")).toBeTruthy();
    fireEvent.click(await screen.findByRole("tab", { name: "世界规则" }));

    expect(await screen.findByText("筑基期不可御空飞行")).toBeTruthy();
    expect(screen.getByText("Hard")).toBeTruthy();
    expect(screen.getByText("不可打破")).toBeTruthy();
  });

  it("shows outline hooks and chapter characters from the current beat", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越在灰桥遭遇伏击。",
          annotations: [],
          word_count: 12,
          length_target_min: 7000,
          length_target_max: 10000,
          status: "revising",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });
    mockedGetMasterOutline.mockResolvedValue({
      outline_id: "outline-1",
      novel_id: "00000000-0000-0000-0000-000000000201",
      title: "默认总纲",
      premise: "",
      ending_anchor: "",
      version: 1,
      arcs: [
        {
          index: 1,
          title: "第一幕",
          summary: "",
          chapter_range_start: 1,
          chapter_range_end: 3,
          status: "Active",
          beats: [
            {
              beat_type: "setup",
              chapter_slot: 1,
              anchored: true,
              intensity: 2,
              summary: "灰桥伏击",
              constraints: [],
              foreshadowing: [{ description: "灰桥石纹", status: "Planted" }],
              character_refs: [{ id: "char-1" }, { id: "char-2" }],
              plotlines: [],
              dependencies: [],
              sort_order: 1,
            },
          ],
        },
      ],
    });
    mockedListCharacters.mockResolvedValue({
      characters: [
        {
          id: "char-1",
          novel_id: "00000000-0000-0000-0000-000000000201",
          name: "林越",
          aliases: [],
          role: "主角",
          traits: [],
          relationships: [{ target: "char-2", type: "盟友", description: "共同守护灰桥" }],
          arc_stage: "Awakening",
          arc_beats: [],
          rule_bindings: [],
          first_appearance_chapter: 1,
          status: "Active",
          died_in_chapter: null,
        },
        {
          id: "char-2",
          novel_id: "00000000-0000-0000-0000-000000000201",
          name: "苏瑶",
          aliases: [],
          role: "同伴",
          traits: [],
          relationships: [],
          arc_stage: "Awakening",
          arc_beats: [],
          rule_bindings: [],
          first_appearance_chapter: 1,
          status: "Active",
          died_in_chapter: null,
        },
      ],
    });

    render(<Editor />);

    expect(await screen.findByText("灰桥伏击")).toBeTruthy();

    const rightPanelTabs = screen.getByRole("tablist", { name: "右侧面板" });
    fireEvent.click(within(rightPanelTabs).getByRole("tab", { name: "钩子/伏笔" }));
    expect(await screen.findByText("灰桥石纹")).toBeTruthy();
    expect(screen.getByText("Planted")).toBeTruthy();

    fireEvent.click(within(rightPanelTabs).getByRole("tab", { name: "人物速览" }));
    expect(await screen.findByText("林越")).toBeTruthy();
    expect(screen.getByText("主角")).toBeTruthy();
    expect(screen.getByText("林越 -> 苏瑶")).toBeTruthy();
    expect(screen.getByText("盟友：共同守护灰桥")).toBeTruthy();
  });

  it("shows realtime revision hunks and applies the selected hunk payload", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      revisionHunks: [
        {
          chapterId: "00000000-0000-0000-0000-000000000301",
          hunkId: "revision-hunk-1",
          before: "自己还有退路",
          after: "自己已经没有退路",
          status: "created",
          action: null,
        },
      ],
    });
    mockedGetSceneDraft.mockResolvedValue(null);
    mockedListChapters.mockResolvedValue({
      chapters: [
        {
          chapter_id: "00000000-0000-0000-0000-000000000301",
          novel_id: "00000000-0000-0000-0000-000000000201",
          chapter_number: 1,
          title: "第一章 余烬",
          draft: "",
          content: "林越低声说，自己还有退路。山风吹过。",
          annotations: [],
          word_count: 19,
          length_target_min: 7000,
          length_target_max: 10000,
          status: "revising",
          created_at: "2026-07-01T00:00:00Z",
          updated_at: "2026-07-01T00:00:00Z",
          published_at: null,
        },
      ],
    });
    mockedApplyRevisionHunk.mockResolvedValue({
      hunk_id: "revision-hunk-1",
      action: "accept",
      chapter_id: "00000000-0000-0000-0000-000000000301",
      content: "林越低声说，自己已经没有退路。山风吹过。",
      word_count: 21,
    });

    render(<Editor />);

    fireEvent.keyDown(window, { key: "4", ctrlKey: true });

    expect(await screen.findByTestId("revision-hunk-revision-hunk-1")).toBeTruthy();
    expect(
      screen.getByText((_, element) => element?.textContent === "+ 自己已经没有退路"),
    ).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "确认此段" }));

    await waitFor(() => {
      expect(mockedApplyRevisionHunk).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "00000000-0000-0000-0000-000000000301",
        {
          hunk_id: "revision-hunk-1",
          before: "自己还有退路",
          after: "自己已经没有退路",
          action: "accept",
        },
      );
    });
  });

  it("autosaves dirty drafts with the current base revision", async () => {
    vi.useFakeTimers();
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue({
      scene_id: "00000000-0000-0000-0000-000000000113",
      revision: 1,
      draft_text: "loaded draft",
    });
    mockedSaveSceneDraft.mockResolvedValue({
      scene_id: "00000000-0000-0000-0000-000000000113",
      revision: 2,
      draft_text: "revised scene",
    });

    render(<Editor />);

    await Promise.resolve();
    expect(mockedGetSceneDraft).toHaveBeenCalled();

    fireEvent.change(screen.getByLabelText("场景草稿"), {
      target: { value: "revised scene" },
    });
    await vi.advanceTimersByTimeAsync(900);
    await Promise.resolve();

    expect(mockedSaveSceneDraft).toHaveBeenCalledWith(
      "00000000-0000-0000-0000-000000000201",
      "00000000-0000-0000-0000-000000000113",
      {
        base_revision: 1,
        draft_text: "revised scene",
      },
    );
  });

  it("shows autosave errors in the latest selected language", async () => {
    vi.useFakeTimers();
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
      language: "en",
    });
    mockedGetSceneDraft.mockResolvedValue({
      scene_id: "00000000-0000-0000-0000-000000000113",
      revision: 1,
      draft_text: "loaded draft",
    });
    mockedSaveSceneDraft.mockRejectedValue(new Error("storage offline"));

    render(<Editor />);

    await Promise.resolve();
    fireEvent.change(screen.getByLabelText("Scene draft"), {
      target: { value: "draft with autosave failure" },
    });
    useSessionStore.getState().setLanguage("zh");

    await act(async () => {
      await vi.advanceTimersByTimeAsync(900);
      await Promise.resolve();
    });
    vi.useRealTimers();

    expect(await screen.findByText("无法自动保存草稿。")).toBeTruthy();
    expect(screen.queryByText("Unable to autosave draft.")).toBeNull();
  });

  it("shows draft conflict recovery actions", async () => {
    vi.useFakeTimers();
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      currentNovelName: "Ash Crown",
    });
    mockedGetSceneDraft.mockResolvedValue({
      scene_id: "00000000-0000-0000-0000-000000000113",
      revision: 1,
      draft_text: "loaded draft",
    });
    mockedSaveSceneDraft.mockRejectedValue(new Error("409 Conflict"));
    mockedRecoverDraftConflict.mockResolvedValue({
      action: "draft-conflict",
      status: "needs_user_action",
      message: "Reload scene or keep local copy before saving again.",
    });

    render(<Editor />);

    await act(async () => {
      await Promise.resolve();
      fireEvent.change(screen.getByLabelText("场景草稿"), {
        target: { value: "conflicting scene" },
      });
      await vi.advanceTimersByTimeAsync(900);
      await Promise.resolve();
    });
    vi.useRealTimers();

    expect(await screen.findByRole("button", { name: "重新加载场景" })).toBeTruthy();
    expect(screen.getByRole("button", { name: "保留本地副本" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "保留本地副本" }));

    await waitFor(() => {
      expect(mockedRecoverDraftConflict).toHaveBeenCalled();
    });
    expect(await screen.findByText("Reload scene or keep local copy before saving again.")).toBeTruthy();
  });
});
