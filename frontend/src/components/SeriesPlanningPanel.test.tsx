import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { SeriesPlanningPanel } from "./SeriesPlanningPanel";

describe("SeriesPlanningPanel", () => {
  it("renders outline, world bible, characters, branches, and snapshots", () => {
    render(
      <SeriesPlanningPanel
        outline={{
          outline_id: "outline-1",
          novel_id: "novel-1",
          title: "九霄之巅",
          premise: "废柴少年踏上巅峰",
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
              beats: [
                {
                  beat_type: "Setup",
                  chapter_slot: 1,
                  anchored: true,
                  intensity: 0.3,
                  summary: "废柴现世",
                  constraints: [{ kind: "WorldRule", label: "突破消耗寿命" }],
                  foreshadowing: [{ description: "灰桥伏笔", status: "Planted" }],
                  character_refs: [{ descriptor: "主角", resolved_character_id: "char-1" }],
                  plotlines: ["Lost flame throne"],
                  dependencies: [],
                  sort_order: 0,
                },
                {
                  beat_type: "Choice",
                  chapter_slot: null,
                  anchored: false,
                  intensity: 0.5,
                  summary: "选择黑化支线",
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
        }}
        worldBible={{
          novel_id: "novel-1",
          settings: [{ kind: "power", name: "修仙体系" }],
          rules: [{ id: "rule-1", description: "突破消耗寿命" }],
          locations: [{ name: "九霄大陆" }],
          timeline: [],
          version: 1,
        }}
        characters={[
          {
            id: "char-1",
            novel_id: "novel-1",
            name: "林越",
            aliases: ["林少"],
            role: "protagonist",
            traits: ["骄傲"],
            relationships: [{ target: "苏瑶", type: "师徒" }],
            arc_stage: "awakening",
            arc_beats: [],
            rule_bindings: [],
            first_appearance_chapter: 1,
            status: "active",
          },
        ]}
        branches={[
          {
            id: "branch-1",
            label: "主角黑化线",
            status: "Active",
            parent_label: "主线",
            diff_summary: "第二卷改为主角主动复仇",
            conflict_count: 2,
            diff_items: [
              {
                kind: "outline_title",
                label: "总纲标题",
                before: "九霄之巅",
                after: "九霄之巅：黑化线",
              },
              {
                kind: "arc_title",
                label: "Arc 1",
                before: "深渊觉醒",
                after: "黑化复仇",
              },
            ],
          },
        ]}
        snapshots={[{ id: "snap-1", snapshot_type: "manual", created_at: "2026-07-01" }]}
      />,
    );

    expect(screen.getByText("九霄之巅")).toBeTruthy();
    expect(screen.getByText("深渊觉醒")).toBeTruthy();
    expect(screen.getByText("废柴现世")).toBeTruthy();
    expect(screen.getByText("总纲节点树")).toBeTruthy();
    expect(screen.getByText("已锚定 ch.1")).toBeTruthy();
    expect(screen.getByText("浮动")).toBeTruthy();
    expect(screen.getByText("约束：突破消耗寿命")).toBeTruthy();
    expect(screen.getByText("伏笔：灰桥伏笔")).toBeTruthy();
    expect(screen.getByText("人物：主角 → char-1")).toBeTruthy();
    expect(screen.getByText("主线：Lost flame throne")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "折叠弧 深渊觉醒" }));
    expect(screen.queryByText("选择黑化支线")).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "展开弧 深渊觉醒" }));
    expect(screen.getByText("选择黑化支线")).toBeTruthy();
    expect(screen.getByText("修仙体系")).toBeTruthy();
    expect(screen.getByText("突破消耗寿命")).toBeTruthy();
    expect(screen.getAllByText("林越").length).toBeGreaterThan(1);
    expect(screen.getByText("人物关系图")).toBeTruthy();
    expect(screen.getByText("林越 -> 苏瑶")).toBeTruthy();
    expect(screen.getByText("主角黑化线")).toBeTruthy();
    expect(screen.getByText("manual")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "查看分支 主角黑化线" }));
    expect(screen.getByText("分支详情")).toBeTruthy();
    expect(screen.getByText("来源：主线")).toBeTruthy();
    expect(screen.getByText("第二卷改为主角主动复仇")).toBeTruthy();
    expect(screen.getByText("冲突：2 处")).toBeTruthy();
    expect(screen.getByText("总纲标题")).toBeTruthy();
    expect(screen.getByText("九霄之巅 → 九霄之巅：黑化线")).toBeTruthy();
    expect(screen.getByText("Arc 1")).toBeTruthy();
    expect(screen.getByText("深渊觉醒 → 黑化复仇")).toBeTruthy();
    expect(screen.getByText("已处理 0 / 2 项")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "总纲标题 采用分支" }));
    expect(screen.getByText("总纲标题：采用分支")).toBeTruthy();
    expect(screen.getByText("已处理 1 / 2 项")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "Arc 1 保留主线" }));
    expect(screen.getByText("Arc 1：保留主线")).toBeTruthy();
    expect(screen.getByText("已处理 2 / 2 项")).toBeTruthy();
  });

  it("submits branch merge and abandon actions", () => {
    const onMergeBranch = vi.fn();
    const onAbandonBranch = vi.fn();

    render(
      <SeriesPlanningPanel
        outline={null}
        worldBible={null}
        characters={[]}
        branches={[
          {
            id: "branch-1",
            label: "主角黑化线",
            status: "Active",
            parent_label: "主线",
          },
        ]}
        onMergeBranch={onMergeBranch}
        onAbandonBranch={onAbandonBranch}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "合并分支 主角黑化线" }));
    expect(onMergeBranch).toHaveBeenCalledWith("branch-1");

    fireEvent.click(screen.getByRole("button", { name: "放弃分支 主角黑化线" }));
    expect(onAbandonBranch).toHaveBeenCalledWith("branch-1");
  });

  it("renders master outline snapshots as a timeline", () => {
    const onRestoreSnapshot = vi.fn();

    render(
      <SeriesPlanningPanel
        outline={null}
        worldBible={null}
        characters={[]}
        snapshots={[
          {
            id: "snap-1",
            snapshot_type: "manual",
            triggered_by_chapter: "chapter-7",
            created_at: "2026-07-01T12:30:00Z",
          },
        ]}
        onRestoreSnapshot={onRestoreSnapshot}
      />,
    );

    expect(screen.getByLabelText("总纲快照时间线")).toBeTruthy();
    expect(screen.getByText("触发章节：chapter-7")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "恢复快照 manual" }));

    expect(onRestoreSnapshot).toHaveBeenCalledWith("snap-1");
  });

  it("marks unresolved character descriptors in outline beats", () => {
    render(
      <SeriesPlanningPanel
        outline={{
          outline_id: "outline-1",
          novel_id: "novel-1",
          title: "九霄之巅",
          premise: "废柴少年踏上巅峰",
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
              beats: [
                {
                  beat_type: "Setup",
                  chapter_slot: 1,
                  anchored: true,
                  intensity: 0.3,
                  summary: "废柴现世",
                  constraints: [],
                  foreshadowing: [],
                  character_refs: [
                    { descriptor: "主角", resolved_character_id: "char-1" },
                    { descriptor: "mentor_figure" },
                  ],
                  plotlines: [],
                  dependencies: [],
                  sort_order: 0,
                },
              ],
            },
          ],
        }}
        worldBible={null}
        characters={[]}
      />,
    );

    expect(screen.getByLabelText("人物引用 主角 已解析").className).toContain("bg-emerald");
    expect(screen.getByLabelText("人物引用 mentor_figure 未解析").className).toContain("bg-orange");
  });

  it("opens the selected branch in an independent detail page", () => {
    const onOpenBranchDetail = vi.fn();

    render(
      <SeriesPlanningPanel
        outline={null}
        worldBible={null}
        characters={[]}
        branches={[
          {
            id: "branch-1",
            label: "主角黑化线",
            status: "Active",
            parent_label: "九霄之巅",
            diff_summary: "第二卷改为主角主动复仇",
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
        ]}
        onOpenBranchDetail={onOpenBranchDetail}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "打开分支详情页 主角黑化线" }));

    expect(onOpenBranchDetail).toHaveBeenCalledWith({
      id: "branch-1",
      label: "主角黑化线",
      status: "Active",
      parent_label: "九霄之巅",
      diff_summary: "第二卷改为主角主动复仇",
      conflict_count: 2,
      diff_items: [
        {
          kind: "outline_title",
          label: "总纲标题",
          before: "九霄之巅",
          after: "九霄之巅：黑化线",
        },
      ],
    });
  });

  it("reorders beats inside an arc by drag and drop", () => {
    const onReorderBeats = vi.fn();

    render(
      <SeriesPlanningPanel
        outline={{
          outline_id: "outline-1",
          novel_id: "novel-1",
          title: "九霄之巅",
          premise: "废柴少年踏上巅峰",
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
              beats: [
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
                  sort_order: 0,
                },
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
                  sort_order: 1,
                },
              ],
            },
          ],
        }}
        worldBible={null}
        characters={[]}
        onReorderBeats={onReorderBeats}
      />,
    );

    fireEvent.dragStart(screen.getByLabelText("拖动 Beat 废柴现世"));
    fireEvent.drop(screen.getByLabelText("放置到 Beat 选择黑化支线"));

    expect(onReorderBeats).toHaveBeenCalledWith(1, ["选择黑化支线", "废柴现世"]);
  });
});
