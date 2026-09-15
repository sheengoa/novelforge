import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import {
  applyRevisionHunk,
  cancelLegacyNovelJob,
  completeGuidedSetup,
  createNovelChapter,
  createRevisionRepairJob,
  deleteNovelChapter,
  getCreationReadiness,
  getGuidedSetupDraft,
  getLegacyAgentFlow,
  getLegacyContextDetails,
  getLegacyContextOverview,
  getMasterOutline,
  getNovelSettings,
  getSceneDraft,
  getWorkbenchSnapshot,
  getWorldBible,
  listCharacters,
  listChapters,
  listInterventions,
  listLegacyCharacters,
  listLegacyPlotlines,
  produceNextChapterPlan,
  publishNovelChapter,
  resetLegacyNovelProject,
  saveSceneDraft,
  sendLegacyAgentMessage,
  writeLegacyNovelSeries,
} from "../api/client";
import { useEditorStore } from "../stores/editorStore";
import { useSessionStore } from "../stores/sessionStore";
import { Editor } from "./Editor";

vi.mock("../api/client", async () => {
  const actual = await vi.importActual<typeof import("../api/client")>("../api/client");
  return {
    ...actual,
    applyRevisionHunk: vi.fn(),
    cancelLegacyNovelJob: vi.fn(),
    completeGuidedSetup: vi.fn(),
    createNovelChapter: vi.fn(),
    createRevisionRepairJob: vi.fn(),
    deleteNovelChapter: vi.fn(),
    getGuidedSetupDraft: vi.fn(),
    getMasterOutline: vi.fn(),
    getNovelSettings: vi.fn(),
    getSceneDraft: vi.fn(),
    getWorkbenchSnapshot: vi.fn(),
    getWorldBible: vi.fn(),
    listCharacters: vi.fn(),
    listChapters: vi.fn(),
    listInterventions: vi.fn(),
    // PERF-13 并行预取：不 mock 会走真实 fetch，测试环境全数失败并覆盖 actionMessage。
    getCreationReadiness: vi.fn(),
    getLegacyAgentFlow: vi.fn(),
    getLegacyContextDetails: vi.fn(),
    getLegacyContextOverview: vi.fn(),
    listLegacyCharacters: vi.fn(),
    listLegacyPlotlines: vi.fn(),
    produceNextChapterPlan: vi.fn(),
    publishNovelChapter: vi.fn(),
    resetLegacyNovelProject: vi.fn(),
    saveSceneDraft: vi.fn(),
    sendLegacyAgentMessage: vi.fn(),
    writeLegacyNovelSeries: vi.fn(),
  };
});

const mockedApplyRevisionHunk = vi.mocked(applyRevisionHunk);
const mockedCancelLegacyNovelJob = vi.mocked(cancelLegacyNovelJob);
const mockedCompleteGuidedSetup = vi.mocked(completeGuidedSetup);
const mockedCreateNovelChapter = vi.mocked(createNovelChapter);
const mockedCreateRevisionRepairJob = vi.mocked(createRevisionRepairJob);
const mockedDeleteNovelChapter = vi.mocked(deleteNovelChapter);
const mockedGetGuidedSetupDraft = vi.mocked(getGuidedSetupDraft);
const mockedGetMasterOutline = vi.mocked(getMasterOutline);
const mockedGetNovelSettings = vi.mocked(getNovelSettings);
const mockedGetSceneDraft = vi.mocked(getSceneDraft);
const mockedGetWorkbenchSnapshot = vi.mocked(getWorkbenchSnapshot);
const mockedGetWorldBible = vi.mocked(getWorldBible);
const mockedListCharacters = vi.mocked(listCharacters);
const mockedListChapters = vi.mocked(listChapters);
const mockedListInterventions = vi.mocked(listInterventions);
const mockedProduceNextChapterPlan = vi.mocked(produceNextChapterPlan);
const mockedPublishNovelChapter = vi.mocked(publishNovelChapter);
const mockedResetLegacyNovelProject = vi.mocked(resetLegacyNovelProject);
const mockedSaveSceneDraft = vi.mocked(saveSceneDraft);
const mockedSendLegacyAgentMessage = vi.mocked(sendLegacyAgentMessage);
const mockedWriteLegacyNovelSeries = vi.mocked(writeLegacyNovelSeries);
const mockedGetCreationReadiness = vi.mocked(getCreationReadiness);
const mockedGetLegacyAgentFlow = vi.mocked(getLegacyAgentFlow);
const mockedGetLegacyContextDetails = vi.mocked(getLegacyContextDetails);
const mockedGetLegacyContextOverview = vi.mocked(getLegacyContextOverview);
const mockedListLegacyCharacters = vi.mocked(listLegacyCharacters);
const mockedListLegacyPlotlines = vi.mocked(listLegacyPlotlines);

const NOVEL_ID = "00000000-0000-0000-0000-000000000201";
const CHAPTER_ID = "00000000-0000-0000-0000-000000000301";

const snapshot = () => ({
  contract_version: "novel-workbench/v1" as const,
  project_id: NOVEL_ID,
  title: "Ash Crown",
  phase: "setup_dossier",
  messages: [
    {
      id: "director-1",
      role: "Director",
      status: "idle",
      content: "档案已准备，可以继续推进。",
      created_at: "2026-07-01T09:00:00Z",
      questions: [],
      quick_replies: [],
    },
  ],
  decision_cards: [],
  job: null,
  chapters: [
    {
      id: CHAPTER_ID,
      number: 1,
      title: "第一章 余烬",
      status: "draft",
      content: "夜色如墨，林越盘膝坐于山巅。",
    },
  ],
  dossier: {
    // novel-workbench/v1 契约顶层形状（见 generated/novel-workbench-v1.d.ts）。
    target_reader: "成年玄幻读者",
    long_term_promise: "找回失落的城",
    current_step: null,
    draft: {},
    // 契约对象开放（serde 允许未知字段），以下为工作台立意页消费的附加键。
    status: "confirmed",
    premise: "废墟上的继承者寻找失落的王冠。",
    genre: "奇幻",
    protagonist: "林越",
    core_conflict: "传承与代价",
    tone: "克制",
    pending_notes: ["王冠的代价"],
    pending_field_candidates: [],
  },
  context: {
    // novel-workbench/v1 契约顶层形状。
    outline: { status: "empty", premise: "", acts: [], beats: [] },
    world: { rules: [], locations: [], timeline: [] },
    world_rules: [],
    characters: [],
    plotlines: [{ title: "王冠继承线" }],
    // 工作台消费的附加键。
    chapter_count: 1,
    pending_interventions_total: 0,
    revision_hunks_total: 0,
    continuity_memory_total: 1,
  },
  revision: null,
  intervention: null,
});

function resetSessionState() {
  useSessionStore.setState({
    currentNovelId: null,
    currentNovelName: "Ember Ascendant",
    currentPage: "dashboard",
    currentTaskId: null,
    websocketStatus: "idle",
    acceptedSceneCount: 0,
    blockedSceneCount: 0,
    currentJobStep: null,
    liveGenerationJobId: null,
    liveGenerationOperation: null,
    liveGeneratedText: "",
    liveGenerationSequence: 0,
    liveGenerationStatus: "idle",
    liveGenerationError: null,
    liveGenerationInterruption: null,
    streamAnnotations: [],
    revisionHunks: [],
    agentStatuses: [],
    v2FrameSender: null,
    toasts: [],
    characterChangeDetailContext: null,
    masterOutlineBranchDetailContext: null,
    interventionNotificationVersion: 0,
    riskScore: 0,
    riskAction: null,
  });
}

function selectNovel() {
  useSessionStore.setState({
    currentNovelId: NOVEL_ID,
    currentNovelName: "Ash Crown",
    currentPage: "editor",
  });
}

async function openExistingContentFlow() {
  await waitFor(() => expect(screen.getByTestId("start-choice-continue-existing")).toBeTruthy());
  fireEvent.click(screen.getByTestId("start-choice-continue-existing"));
  await waitFor(() => expect((screen.getByRole("textbox") as HTMLInputElement).disabled).toBe(false));
}

function mockCommonApis() {
  mockedGetWorkbenchSnapshot.mockResolvedValue(snapshot());
  // PERF-13 并行预取的默认成功返回，避免聚合失败提示覆盖测试断言的消息。
  mockedGetCreationReadiness.mockResolvedValue({ status: "ready", checks: {} });
  mockedGetLegacyAgentFlow.mockResolvedValue({ messages: [] });
  mockedGetLegacyContextDetails.mockResolvedValue({});
  mockedGetLegacyContextOverview.mockResolvedValue({});
  mockedListLegacyCharacters.mockResolvedValue({ characters: [] });
  mockedListLegacyPlotlines.mockResolvedValue({ plotlines: [] });
  mockedGetSceneDraft.mockResolvedValue({ scene_id: "scene-1", draft_text: "夜色如墨，林越盘膝坐于山巅。", revision: 1 });
  mockedGetNovelSettings.mockResolvedValue({
    novel_id: NOVEL_ID,
    default_length_target_min: 1800,
    default_length_target_max: 2400,
  });
  mockedGetGuidedSetupDraft.mockResolvedValue({
    current_step: null,
    draft: {},
    updated_at: "",
  });
  mockedListChapters.mockResolvedValue({
    chapters: [
      {
        chapter_id: CHAPTER_ID,
        novel_id: NOVEL_ID,
        chapter_number: 1,
        title: "第一章 余烬",
        draft: "",
        content: "夜色如墨，林越盘膝坐于山巅。",
        annotations: [],
        word_count: 18,
        length_target_min: null,
        length_target_max: null,
        status: "draft",
        created_at: "2026-07-01T00:00:00Z",
        updated_at: "2026-07-01T00:00:00Z",
        published_at: null,
      },
    ],
  });
  mockedGetMasterOutline.mockResolvedValue({
    outline_id: "outline-1",
    novel_id: NOVEL_ID,
    title: "默认总纲",
    premise: "废墟上的继承者寻找失落的王冠。",
    ending_anchor: "完成继承并承担代价。",
    version: 1,
    arcs: [],
  });
  mockedGetWorldBible.mockResolvedValue({
    novel_id: NOVEL_ID,
    version: 1,
    settings: [],
    rules: [],
    locations: [],
    timeline: [],
  });
  mockedListCharacters.mockResolvedValue({ characters: [] });
  mockedListInterventions.mockResolvedValue({ interventions: [] });
  mockedCompleteGuidedSetup.mockResolvedValue({
    outline: {
      outline_id: "outline-1",
      novel_id: NOVEL_ID,
      title: "默认总纲",
      premise: "废墟上的继承者寻找失落的王冠。",
      ending_anchor: "完成继承并承担代价。",
      version: 1,
      arcs: [],
    },
    world_bible: { novel_id: NOVEL_ID, version: 1, settings: [], rules: [], locations: [], timeline: [] },
    characters: [],
    initial_cross_validation: { finding_count: 0, findings: [] },
  });
  mockedSendLegacyAgentMessage.mockResolvedValue({
    message: {
      id: "agent-2",
      role: "agent",
      title: "Director",
      body: "已收到，我会继续推进。",
      timestamp: "09:01",
      quickReplies: [],
      questions: [],
    },
    agent_messages: [
      {
        id: "user-2",
        role: "user",
        title: "User",
        body: "补充本章意图",
        timestamp: "09:00",
      },
      {
        id: "agent-2",
        role: "agent",
        title: "Director",
        body: "已收到，我会继续推进。",
        timestamp: "09:01",
        quickReplies: [],
        questions: [],
      },
    ],
  });
}

describe("Editor", () => {
  beforeEach(() => {
    window.localStorage.clear();
    useEditorStore.setState(useEditorStore.getInitialState(), true);
    resetSessionState();
    mockCommonApis();
    mockedApplyRevisionHunk.mockResolvedValue({
      hunk_id: "hunk-1",
      action: "accept",
      chapter_id: CHAPTER_ID,
      content: "夜色如墨，林越已经没有退路。",
      word_count: 18,
    });
  mockedProduceNextChapterPlan.mockResolvedValue({
      mode: "next_chapter",
      history: [],
      stages: ["目标", "冲突", "结尾钩子"],
      pending_intervention: null,
    });
    mockedWriteLegacyNovelSeries.mockResolvedValue({
      project_id: NOVEL_ID,
      status: "queued",
      job: { id: "job-1", project_id: NOVEL_ID, status: "queued", context: {} },
    });
  mockedCancelLegacyNovelJob.mockResolvedValue({
      id: "job-1",
      project_id: NOVEL_ID,
      status: "cancelled",
      context: {},
    });
    mockedResetLegacyNovelProject.mockResolvedValue({ project_id: NOVEL_ID, reset: true });
  });
  mockedCreateRevisionRepairJob.mockResolvedValue({
    revision_request_id: "revision-request-1",
    chapter_id: CHAPTER_ID,
    job: {
      queue_job_id: "revision-job-1",
      job_kind: "revision_repair",
      status: "queued",
      progress_step: "queued",
      progress_percent: 0,
      payload_json: {},
    },
  });

  afterEach(() => {
    vi.clearAllMocks();
    vi.restoreAllMocks();
  });

  it("shows the empty state without legacy writing controls", () => {
    render(<Editor />);

    expect(screen.getByTestId("novel-empty-editor")).toBeTruthy();
    expect(screen.getByText("请先创建或选择一部小说，再打开工作台。")).toBeTruthy();
    expect(screen.queryByRole("button", { name: "请求写作" })).toBeNull();
    expect(screen.queryByText("场景草稿")).toBeNull();
  });

  it("renders the frozen workbench tabs and internal Agent roster", async () => {
    selectNovel();
    render(<Editor />);

    await waitFor(() => expect(screen.getByTestId("novel-v2-workbench")).toBeTruthy());
    expect(screen.getByRole("button", { name: "档案" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByTestId("setup-dossier-panel")).toBeTruthy();
    expect(screen.getByTestId("context-overview-board")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "内部协作" }));
    expect(screen.getByText("Writer")).toBeTruthy();
    expect(screen.getByText("Continuity")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "章节" }));
    expect(screen.getByTestId("chapter-plan-panel")).toBeTruthy();
    expect(screen.getByText("当前章节大纲")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "写作" }));
    expect(screen.getByRole("button", { name: "写作" }).getAttribute("aria-pressed")).toBe("true");
    expect(screen.getByText("正文预览")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "修订" }));
    expect(screen.getByText("修订审查")).toBeTruthy();
  });

  it("keeps a new workbench empty instead of rendering the editor demo chapter", async () => {
    selectNovel();
    window.localStorage.setItem(
      "novelforge.editor.defaultWordCountTarget",
      JSON.stringify({ min: 7000, max: 10000 }),
    );
    mockedGetWorkbenchSnapshot.mockResolvedValue({ ...snapshot(), chapters: [] });
    mockedListChapters.mockResolvedValue({ chapters: [] });
    mockedGetSceneDraft.mockResolvedValue(null);

    render(<Editor />);

    await waitFor(() => expect(screen.getByText("未命名章节")).toBeTruthy());
    await waitFor(() => expect(screen.getByTestId("word-count-target").textContent).toContain("1,800-2,400 字"));
    fireEvent.click(screen.getByRole("button", { name: "写作" }));
    expect(screen.getByText((_, element) => element?.textContent === "Manuscript · chapter-draft")).toBeTruthy();
    expect(screen.getByText("等待生成章节")).toBeTruthy();
    expect(screen.getByText("还没有章节正文，先生成一章。")).toBeTruthy();
    expect(screen.queryByText("第七章：债炉 场景三")).toBeNull();
    expect(screen.queryByText("正文加载中")).toBeNull();
  });

  it("persists both sides of a Director conversation", async () => {
    selectNovel();
    render(<Editor />);
    await openExistingContentFlow();

    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "补充本章意图" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() =>
      expect(mockedSendLegacyAgentMessage).toHaveBeenCalledWith(
        NOVEL_ID,
        expect.objectContaining({
          message: "补充本章意图",
          record_user_message: true,
        }),
      ),
    );
    expect(await screen.findByText("已收到，我会继续推进。")).toBeTruthy();
  });

  it("routes /outline through the chapter planning Agent flow", async () => {
    selectNovel();
    render(<Editor />);
    await openExistingContentFlow();

    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "/outline 展开下一章场景大纲" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => expect(mockedProduceNextChapterPlan).toHaveBeenCalledWith(NOVEL_ID, {
      human_intervention_required: false,
    }));
    expect(await screen.findByText(/场景大纲已生成/)).toBeTruthy();
  });

  it("starts guided setup from the Agent command and advances its conversation", async () => {
    selectNovel();
    render(<Editor />);
    await waitFor(() => expect(screen.getByTestId("start-choice-from-scratch")).toBeTruthy());
    fireEvent.click(screen.getByTestId("start-choice-from-scratch"));
    fireEvent.click(screen.getByTestId("setup-choice-focused"));
    await waitFor(() => expect((screen.getByRole("textbox") as HTMLInputElement).disabled).toBe(false));

    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "/guide start" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    expect(await screen.findByText(/主题一：前提与结局/)).toBeTruthy();

    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "一个寻找王冠的继承者。" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));
    expect(await screen.findByText(/主题二：主要人物/)).toBeTruthy();
  });

  it("routes /revise to the live revision repair job", async () => {
    selectNovel();
    render(<Editor />);
    await openExistingContentFlow();
    useSessionStore.setState({ currentTaskId: "job-1" });

    fireEvent.change(screen.getByRole("textbox"), {
      target: { value: "/revise 把这段改得更克制" },
    });
    fireEvent.click(screen.getByRole("button", { name: "发送" }));

    await waitFor(() => expect(mockedCreateRevisionRepairJob).toHaveBeenCalledWith("job-1"));
  });

  it("starts single and continuous writing through the legacy series contract", async () => {
    selectNovel();
    render(<Editor />);
    await waitFor(() => expect(screen.getByTestId("serial-request-button")).toBeTruthy());

    fireEvent.click(screen.getByTestId("serial-request-button"));
    await waitFor(() => expect(mockedWriteLegacyNovelSeries).toHaveBeenCalledWith(
      NOVEL_ID,
      expect.objectContaining({ chapter_count: 1 }),
    ));

    useSessionStore.setState({ currentTaskId: null });
    await waitFor(() => expect((screen.getByTestId("serial-request-button") as HTMLButtonElement).disabled).toBe(false));
    fireEvent.click(screen.getByRole("button", { name: "连续" }));
    fireEvent.change(screen.getByTestId("writing-chapter-count"), { target: { value: "4" } });
    fireEvent.click(screen.getByTestId("serial-request-button"));

    await waitFor(() => expect(mockedWriteLegacyNovelSeries).toHaveBeenLastCalledWith(
      NOVEL_ID,
      expect.objectContaining({ chapter_count: 4 }),
    ));
  });

  it("cancels a queued continuous writing job", async () => {
    selectNovel();
    render(<Editor />);
    await waitFor(() => expect(screen.getByTestId("serial-request-button")).toBeTruthy());

    fireEvent.click(screen.getByTestId("serial-request-button"));
    await waitFor(() => expect(screen.getByTestId("serial-cancel-button")).toBeTruthy());
    fireEvent.click(screen.getByTestId("serial-cancel-button"));

    await waitFor(() => expect(mockedCancelLegacyNovelJob).toHaveBeenCalledWith(NOVEL_ID, "job-1"));
    expect(await screen.findByText("连续写作任务已取消。")).toBeTruthy();
  });

  it("exports chapters from the progress header", async () => {
    selectNovel();
    const createObjectUrl = vi.spyOn(URL, "createObjectURL").mockReturnValue("blob:export");
    const revokeObjectUrl = vi.spyOn(URL, "revokeObjectURL").mockImplementation(() => undefined);
    render(<Editor />);
    await waitFor(() => expect(screen.getByRole("button", { name: "导出章节" })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "导出章节" }));
    fireEvent.click(screen.getByTestId("chapter-export-confirm-button"));
    expect(createObjectUrl).toHaveBeenCalled();
    expect(revokeObjectUrl).toHaveBeenCalledWith("blob:export");
  });

  it("resets the project and keeps the editor shell", async () => {
    selectNovel();
    render(<Editor />);
    await waitFor(() => expect(screen.getByRole("button", { name: "项目操作" })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "项目操作" }));
    fireEvent.click(screen.getByRole("button", { name: "清空并重新开始" }));
    fireEvent.click(screen.getByRole("button", { name: "确认清空" }));

    await waitFor(() => expect(mockedResetLegacyNovelProject).toHaveBeenCalledWith(NOVEL_ID));
    expect(await screen.findByText("项目已清空，可以重新开始。")).toBeTruthy();
  });

  it("surfaces reset failures without hiding the workbench", async () => {
    mockedResetLegacyNovelProject.mockRejectedValueOnce(new Error("reset unavailable"));
    selectNovel();
    render(<Editor />);
    await waitFor(() => expect(screen.getByRole("button", { name: "项目操作" })).toBeTruthy());

    fireEvent.click(screen.getByRole("button", { name: "项目操作" }));
    fireEvent.click(screen.getByRole("button", { name: "清空并重新开始" }));
    fireEvent.click(screen.getByRole("button", { name: "确认清空" }));

    expect((await screen.findByRole("alert")).textContent).toContain("reset unavailable");
    expect(screen.getByTestId("novel-v2-workbench")).toBeTruthy();
  });

  it("reviews and applies a revision hunk from the 修订 tab", async () => {
    mockedGetWorkbenchSnapshot.mockResolvedValueOnce({
      ...snapshot(),
      phase: "revision_review",
      context: { ...snapshot().context, revision_hunks_total: 1 },
      revision: {
        id: "revision-1",
        status: "pending",
        hunks: [{ id: "hunk-1", before: "自己还有退路", after: "自己已经没有退路", status: "pending" }],
      },
    });
    selectNovel();
    render(<Editor />);
    await waitFor(() => expect(screen.getByRole("button", { name: "修订" })).toBeTruthy());
    fireEvent.click(screen.getByRole("button", { name: "修订" }));
    expect(await screen.findByText("自己已经没有退路")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "应用到正文" }));
    await waitFor(() => expect(mockedApplyRevisionHunk).toHaveBeenCalledWith(
      NOVEL_ID,
      CHAPTER_ID,
      expect.objectContaining({ hunk_id: "hunk-1", action: "accept" }),
    ));
  });

  it("uses keyboard shortcuts for the four workbench tabs", async () => {
    selectNovel();
    render(<Editor />);
    await waitFor(() => expect(screen.getByRole("button", { name: "档案" })).toBeTruthy());

    fireEvent.keyDown(window, { key: "2", ctrlKey: true });
    expect(screen.getByRole("button", { name: "章节" }).getAttribute("aria-pressed")).toBe("true");
    fireEvent.keyDown(window, { key: "4", ctrlKey: true });
    expect(screen.getByRole("button", { name: "修订" }).getAttribute("aria-pressed")).toBe("true");
  });

  describe("chapter management (BIZ-07)", () => {
    async function openChapterTabs() {
      selectNovel();
      render(<Editor />);
      await waitFor(() => expect(screen.getByRole("button", { name: "章节" })).toBeTruthy());
      fireEvent.click(screen.getByRole("button", { name: "章节" }));
      await waitFor(() =>
        expect(screen.getByTestId(`chapter-tab-${CHAPTER_ID}`)).toBeTruthy(),
      );
    }

    it("creates a chapter, appends a tab and switches to it", async () => {
      await openChapterTabs();
      mockedCreateNovelChapter.mockResolvedValue({
        chapter_id: "00000000-0000-0000-0000-000000000302",
        novel_id: NOVEL_ID,
        chapter_number: 2,
        title: "第 2 章",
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
      });

      fireEvent.click(screen.getByTestId("chapter-create"));

      await waitFor(() =>
        expect(mockedCreateNovelChapter).toHaveBeenCalledWith(NOVEL_ID, {
          title: "第 2 章",
        }),
      );
      expect(
        screen.getByTestId("chapter-tab-00000000-0000-0000-0000-000000000302"),
      ).toBeTruthy();
      expect(screen.getByRole("status").textContent).toContain("已创建第 2 章");
    });

    it("publishes a chapter snapshot and reports success", async () => {
      await openChapterTabs();
      mockedPublishNovelChapter.mockResolvedValue({
        chapter_id: CHAPTER_ID,
        novel_id: NOVEL_ID,
        chapter_number: 1,
        title: "第一章 余烬",
        draft: "",
        content: "夜色如墨，林越盘膝坐于山巅。",
        annotations: [],
        word_count: 14,
        length_target_min: null,
        length_target_max: null,
        status: "published",
        created_at: "2026-07-01T00:00:00Z",
        updated_at: "2026-07-01T00:00:00Z",
        published_at: "2026-07-01T12:00:00Z",
      });

      fireEvent.click(
        screen.getByRole("button", { name: `发布快照：第1章 · 第一章 余烬` }),
      );

      await waitFor(() =>
        expect(mockedPublishNovelChapter).toHaveBeenCalledWith(
          NOVEL_ID,
          CHAPTER_ID,
        ),
      );
      expect(screen.getByRole("status").textContent).toContain(
        "第 1 章快照已发布",
      );
    });

    it("deletes a chapter after confirmation and falls back to the first remaining chapter", async () => {
      await openChapterTabs();
      const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(true);
      mockedDeleteNovelChapter.mockResolvedValue({
        deleted: true,
        chapter_id: CHAPTER_ID,
        novel_id: NOVEL_ID,
      });
      mockedListChapters.mockResolvedValue({ chapters: [] });

      fireEvent.click(
        screen.getByRole("button", { name: `删除章节：第1章 · 第一章 余烬` }),
      );

      await waitFor(() =>
        expect(mockedDeleteNovelChapter).toHaveBeenCalledWith(
          NOVEL_ID,
          CHAPTER_ID,
        ),
      );
      expect(confirmSpy).toHaveBeenCalledWith(
        expect.stringContaining("确定删除"),
      );
      expect(
        screen.queryByTestId(`chapter-tab-${CHAPTER_ID}`),
      ).toBeNull();
      expect(screen.getByRole("status").textContent).toContain("已删除第 1 章");
    });

    it("keeps the chapter when the delete confirmation is dismissed", async () => {
      await openChapterTabs();
      const confirmSpy = vi.spyOn(window, "confirm").mockReturnValue(false);

      fireEvent.click(
        screen.getByRole("button", { name: `删除章节：第1章 · 第一章 余烬` }),
      );

      await waitFor(() => expect(confirmSpy).toHaveBeenCalled());
      expect(mockedDeleteNovelChapter).not.toHaveBeenCalled();
      expect(screen.getByTestId(`chapter-tab-${CHAPTER_ID}`)).toBeTruthy();
    });
  });

  it("drops an autosave response that races with a scene switch (BIZ-10)", async () => {
    selectNovel();
    render(<Editor />);
    await openExistingContentFlow();

    // 场景 A 的保存请求挂起：响应延迟到用户切走场景之后才回来。
    let resolveSceneSave: (value: {
      scene_id: string;
      revision: number;
      draft_text: string;
    }) => void = () => undefined;
    mockedSaveSceneDraft.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveSceneSave = resolve;
        }),
    );

    // 触发自动保存 debounce（标记 dirty → 800ms 后请求在途）。
    await act(async () => {
      useEditorStore.setState({ saveState: "dirty" });
    });
    await act(async () => {
      await new Promise((resolve) => setTimeout(resolve, 850));
    });
    const sceneIdAtSaveStart = useEditorStore.getState().currentSceneId;
    expect(mockedSaveSceneDraft).toHaveBeenCalledTimes(1);
    expect(mockedSaveSceneDraft).toHaveBeenCalledWith(
      NOVEL_ID,
      sceneIdAtSaveStart,
      expect.objectContaining({ base_revision: 1 }),
    );

    // 模拟保存在途期间用户切换到其他场景（直接改 store，绕过
    // setCurrentScene 自带的 saveState 重置，以便观察防御逻辑是否兜底）。
    act(() => {
      useEditorStore.setState({
        currentSceneId: "00000000-0000-0000-0000-000000000112",
      });
    });

    // 响应晚到：整包丢弃，不 markSaved（saveState 保持 dirty），
    // 也不把旧场景返回的 revision 99 写进 base_revision 状态。
    await act(async () => {
      resolveSceneSave({
        scene_id: sceneIdAtSaveStart,
        revision: 99,
        draft_text: "竞态场景下编辑的正文",
      });
      await Promise.resolve();
    });

    expect(useEditorStore.getState().saveState).toBe("dirty");
    expect(
      mockedSaveSceneDraft.mock.calls.some(([, , request_]) =>
        request_ && "base_revision" in request_ && request_.base_revision === 99,
      ),
    ).toBe(false);
  });
});
