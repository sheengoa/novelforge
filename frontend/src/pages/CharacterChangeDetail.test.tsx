import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";

import { resolveIntervention } from "../api/client";
import { useSessionStore } from "../stores/sessionStore";
import { CharacterChangeDetail } from "./CharacterChangeDetail";

vi.mock("../api/client", async () => {
  const actual = await vi.importActual<typeof import("../api/client")>("../api/client");

  return {
    ...actual,
    resolveIntervention: vi.fn(),
  };
});

const mockedResolveIntervention = vi.mocked(resolveIntervention);

function resetSessionStore() {
  useSessionStore.setState({
    currentNovelId: null,
    currentPage: "character-change-detail",
    characterChangeDetailContext: null,
    language: "zh",
    theme: "light",
  });
}

describe("CharacterChangeDetail", () => {
  beforeEach(() => {
    resetSessionStore();
  });

  afterEach(() => {
    mockedResolveIntervention.mockReset();
    resetSessionStore();
  });

  it("shows structured character change details from the intervention context", () => {
    useSessionStore.setState({
      characterChangeDetailContext: {
        interventionId: "019f1b5a-0000-7000-8000-000000000003",
        description:
          '审阅人物库更新建议：{"name":"林越","traits":["沉默"],"relationships":[{"target":"顾青","relation":"扶住","evidence":"第7章灰桥救援"}],"conflicts":["人物已在第 5 章标记为死亡，新的章节抽取仍包含出场或关系更新","关系字段冲突：顾青 原关系为 仇敌，新候选为 扶住"]}',
      },
    });

    render(<CharacterChangeDetail />);

    expect(screen.getByRole("heading", { name: "人物变更详情页" })).toBeTruthy();
    expect(screen.getByText("审批记录：019f1b5a")).toBeTruthy();
    expect(screen.getByText("目标人物：林越")).toBeTruthy();
    expect(screen.getByText("生命状态")).toBeTruthy();
    expect(screen.getByText("关系字段")).toBeTruthy();
    expect(screen.getByText("字段：生命状态")).toBeTruthy();
    expect(screen.getByText("当前值：死亡")).toBeTruthy();
    expect(screen.getByText("候选值：仍有出场或关系更新")).toBeTruthy();
    expect(screen.getByText("字段：顾青")).toBeTruthy();
    expect(screen.getByText("当前值：仇敌")).toBeTruthy();
    expect(screen.getByText("候选值：扶住")).toBeTruthy();
    expect(screen.getByText("沉默")).toBeTruthy();
    expect(screen.getByText("顾青：扶住")).toBeTruthy();
    expect(screen.getByText("第7章灰桥救援")).toBeTruthy();
    expect(screen.getByText("候选详情 JSON")).toBeTruthy();
    expect(screen.getByText(/"name": "林越"/)).toBeTruthy();
  });

  it("shows nested character field conflicts as field comparisons", () => {
    useSessionStore.setState({
      characterChangeDetailContext: {
        interventionId: "019f1b5a-0000-7000-8000-000000000004",
        description:
          '审阅人物库更新建议：{"name":"林越","conflicts":["人物字段冲突：relationships.顾青.status 已记录为“仇敌”，候选为“盟友”"]}',
      },
    });

    render(<CharacterChangeDetail />);

    expect(screen.getByText("嵌套字段")).toBeTruthy();
    expect(screen.getByText("字段：relationships.顾青.status")).toBeTruthy();
    expect(screen.getByText("当前值：仇敌")).toBeTruthy();
    expect(screen.getByText("候选值：盟友")).toBeTruthy();
  });

  it("approves field-level conflict decisions from the detail page", async () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      characterChangeDetailContext: {
        interventionId: "019f1b5a-0000-7000-8000-000000000014",
        description:
          '审阅人物库更新建议：{"name":"林越","conflicts":["关系字段冲突：顾青 原关系为 仇敌，新候选为 盟友","关系字段冲突：苏瑶 原关系为 师徒，新候选为 疏离"]}',
      },
    });
    mockedResolveIntervention.mockResolvedValue({
      intervention_id: "019f1b5a-0000-7000-8000-000000000014",
      status: "resolved",
      decision: "approve",
      decision_note: null,
    });

    render(<CharacterChangeDetail />);

    fireEvent.click(screen.getByRole("button", { name: "顾青 保留当前字段值" }));
    fireEvent.click(screen.getByRole("button", { name: "苏瑶 采用候选字段值" }));
    fireEvent.click(screen.getByRole("button", { name: "批准人物变更" }));

    await waitFor(() => {
      expect(mockedResolveIntervention).toHaveBeenCalledWith(
        "00000000-0000-0000-0000-000000000201",
        "019f1b5a-0000-7000-8000-000000000014",
        {
          decision: "approve",
          decision_note:
            '{"field_conflict_resolutions":[{"category":"关系字段","field":"顾青","resolution":"keep_existing","current_value":"仇敌","candidate_value":"盟友"},{"category":"关系字段","field":"苏瑶","resolution":"use_candidate","current_value":"师徒","candidate_value":"疏离"}]}',
        },
      );
    });
    expect(await screen.findByText("审批已提交：approve")).toBeTruthy();
    expect(useSessionStore.getState().currentPage).toBe("editor");
  });

  it("previews selected field merge decisions before approval", () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      characterChangeDetailContext: {
        interventionId: "019f1b5a-0000-7000-8000-000000000015",
        description:
          '审阅人物库更新建议：{"name":"林越","conflicts":["关系字段冲突：顾青 原关系为 仇敌，新候选为 盟友","关系字段冲突：苏瑶 原关系为 师徒，新候选为 疏离"]}',
      },
    });

    render(<CharacterChangeDetail />);

    expect(screen.getByText("合并预览")).toBeTruthy();
    expect(screen.getByText("尚未选择字段决策")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "顾青 保留当前字段值" }));
    fireEvent.click(screen.getByRole("button", { name: "苏瑶 采用候选字段值" }));

    expect(screen.getByText("顾青：保留当前值 仇敌")).toBeTruthy();
    expect(screen.getByText("苏瑶：采用候选值 疏离")).toBeTruthy();
  });

  it("applies bulk field merge decisions to every conflict", () => {
    useSessionStore.setState({
      currentNovelId: "00000000-0000-0000-0000-000000000201",
      characterChangeDetailContext: {
        interventionId: "019f1b5a-0000-7000-8000-000000000016",
        description:
          '审阅人物库更新建议：{"name":"林越","conflicts":["关系字段冲突：顾青 原关系为 仇敌，新候选为 盟友","关系字段冲突：苏瑶 原关系为 师徒，新候选为 疏离"]}',
      },
    });

    render(<CharacterChangeDetail />);

    fireEvent.click(screen.getByRole("button", { name: "全部采用候选字段值" }));

    expect(screen.getByText("顾青：采用候选值 盟友")).toBeTruthy();
    expect(screen.getByText("苏瑶：采用候选值 疏离")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "全部保留当前字段值" }));

    expect(screen.getByText("顾青：保留当前值 仇敌")).toBeTruthy();
    expect(screen.getByText("苏瑶：保留当前值 师徒")).toBeTruthy();
  });

  it("returns to the editor when no character change context exists", () => {
    render(<CharacterChangeDetail />);

    expect(screen.getByText("暂无人物变更上下文")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "返回编辑器" }));

    expect(useSessionStore.getState().currentPage).toBe("editor");
  });
});
