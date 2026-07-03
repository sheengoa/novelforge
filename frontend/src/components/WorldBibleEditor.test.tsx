import { fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";

import { WorldBibleEditor } from "./WorldBibleEditor";

describe("WorldBibleEditor", () => {
  beforeEach(() => {
    window.localStorage.clear();
  });

  it("renders structured settings, rules, locations, and timeline entries", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [
            {
              category: "power",
              name: "修仙体系",
              description: "炼气到化神的进阶框架",
            },
          ],
          rules: [
            {
              id: "rule-1",
              scope: "Hard",
              description: "突破消耗寿命",
              breakable: false,
            },
            {
              id: "rule-2",
              scope: "Cultural",
              description: "宗门弟子不得直呼师长名讳",
              breakable: true,
              broken_in_chapter: 12,
              broken_description: "主角公开断绝师徒关系",
            },
          ],
          locations: [
            {
              name: "九霄大陆",
              location_type: "continent",
              description: "修士宗门林立",
            },
            {
              name: "雷劫峰",
              type: "sacred_site",
              parent_id: "九霄大陆",
            },
            {
              name: "引雷台",
              type: "altar",
              parent_id: "雷劫峰",
            },
          ],
          timeline: [
            {
              name: "上古仙魔大战",
              era: "太古纪元",
              description: "仙魔两道分裂",
            },
            {
              name: "天机盘失窃",
              era: "近世",
              description: "宗门封山",
            },
          ],
          version: 3,
        }}
      />,
    );

    expect(screen.getByText("世界观编辑器")).toBeTruthy();
    expect(screen.getByText("设定类别")).toBeTruthy();
    expect(screen.getByText("设定类别树")).toBeTruthy();
    expect(screen.getByRole("button", { name: "power 1 条设定" })).toBeTruthy();
    expect(screen.getByText("当前类别：power")).toBeTruthy();
    expect(screen.getByText("炼气到化神的进阶框架")).toBeTruthy();
    expect(screen.getByText("世界规则")).toBeTruthy();
    expect(screen.getByText("地点/势力")).toBeTruthy();
    expect(screen.getByText("历史时间线")).toBeTruthy();
    expect(screen.getByText("修仙体系")).toBeTruthy();
    expect(screen.getByText("power")).toBeTruthy();
    expect(screen.getByText("突破消耗寿命")).toBeTruthy();
    expect(screen.getByText("Hard")).toBeTruthy();
    expect(screen.getByText("不可打破")).toBeTruthy();
    expect(screen.getByText("已在第 12 章打破")).toBeTruthy();
    expect(screen.getAllByText("雷劫峰").length).toBeGreaterThan(0);
    expect(screen.getByText("上级：九霄大陆")).toBeTruthy();
    expect(screen.getByLabelText("地点分层图谱")).toBeTruthy();
    expect(screen.getByText("第 1 层")).toBeTruthy();
    expect(screen.getByText("第 2 层")).toBeTruthy();
    expect(screen.getByText("第 3 层")).toBeTruthy();
    expect(screen.getAllByText("引雷台 · altar").length).toBeGreaterThan(0);
    expect(screen.getAllByText("上古仙魔大战").length).toBeGreaterThan(0);
    expect(screen.getByText("太古纪元")).toBeTruthy();
    expect(screen.getByLabelText("时间线横轴")).toBeTruthy();
    expect(screen.getByText("太古纪元 节点")).toBeTruthy();
    expect(screen.getByText("近世 节点")).toBeTruthy();
    expect(screen.getAllByText("天机盘失窃").length).toBeGreaterThan(0);
  });

  it("switches setting category details from the category tree", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [
            { category: "power", name: "修仙体系", description: "炼气到化神" },
            { category: "artifact", name: "天机盘", description: "推演命数" },
            { category: "artifact", name: "照妖镜", description: "识破伪装" },
          ],
          rules: [],
          locations: [],
          timeline: [],
          version: 1,
        }}
      />,
    );

    expect(screen.getByRole("button", { name: "artifact 2 条设定" })).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "artifact 2 条设定" }));

    expect(screen.getByText("当前类别：artifact")).toBeTruthy();
    expect(screen.getByText("天机盘")).toBeTruthy();
    expect(screen.getByText("照妖镜")).toBeTruthy();
    expect(screen.queryByText("修仙体系")).toBeNull();
  });

  it("filters world bible entries by keyword", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [
            { category: "power", name: "修仙体系", description: "炼气到化神" },
            { category: "artifact", name: "天机盘", description: "推演命数" },
          ],
          rules: [
            { scope: "Hard", description: "突破消耗寿命", breakable: false },
            { scope: "Soft", description: "禁地不可御剑", breakable: true },
          ],
          locations: [
            { name: "雷劫峰", location_type: "sacred_site", description: "渡劫之地" },
            { name: "藏经阁", location_type: "library", description: "宗门典籍" },
          ],
          timeline: [
            { name: "上古仙魔大战", era: "太古纪元", description: "仙魔两道分裂" },
            { name: "天机盘失窃", era: "近世", description: "宗门封山" },
          ],
          version: 1,
        }}
      />,
    );

    fireEvent.change(screen.getByLabelText("筛选世界观条目"), {
      target: { value: "天机" },
    });

    expect(screen.getByText("天机盘")).toBeTruthy();
    expect(screen.getAllByText("天机盘失窃").length).toBeGreaterThan(0);
    expect(screen.queryByText("修仙体系")).toBeNull();
    expect(screen.queryByText("突破消耗寿命")).toBeNull();
    expect(screen.queryByText("雷劫峰")).toBeNull();
  });

  it("submits a new world rule draft", () => {
    const onSubmitRule = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [],
          timeline: [],
          version: 1,
        }}
        onSubmitRule={onSubmitRule}
      />,
    );

    fireEvent.change(screen.getByLabelText("规则描述"), {
      target: { value: "元婴渡劫必须在雷劫峰" },
    });
    fireEvent.change(screen.getByLabelText("规则类型"), {
      target: { value: "Hard" },
    });
    fireEvent.click(screen.getByLabelText("可打破"));
    fireEvent.click(screen.getByRole("button", { name: "新增世界规则" }));

    expect(onSubmitRule).toHaveBeenCalledWith({
      description: "元婴渡劫必须在雷劫峰",
      scope: "Hard",
      breakable: true,
    });
  });

  it("renders advanced world rule constraints", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [
            {
              description: "元婴渡劫需护法者在场",
              scope: "Hard",
              breakable: true,
              break_condition: "燃烧十年寿元",
              related_setting_id: "setting-power",
              requires_characters: [
                {
                  role_description: "护法者",
                  min_count: 2,
                  must_be_alive: true,
                },
              ],
            },
          ],
          locations: [],
          timeline: [],
          version: 1,
        }}
      />,
    );

    expect(screen.getByText("打破条件：燃烧十年寿元")).toBeTruthy();
    expect(screen.getByText("关联设定：setting-power")).toBeTruthy();
    expect(screen.getByText("角色要求：护法者 · 至少 2 人 · 必须在世")).toBeTruthy();
  });

  it("submits new setting, location, and timeline drafts", () => {
    const onSubmitSetting = vi.fn();
    const onSubmitLocation = vi.fn();
    const onSubmitTimelineEvent = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [],
          timeline: [],
          version: 1,
        }}
        onSubmitSetting={onSubmitSetting}
        onSubmitLocation={onSubmitLocation}
        onSubmitTimelineEvent={onSubmitTimelineEvent}
      />,
    );

    fireEvent.change(screen.getByLabelText("设定名称"), {
      target: { value: "修仙体系" },
    });
    fireEvent.change(screen.getByLabelText("设定类别"), {
      target: { value: "power" },
    });
    fireEvent.change(screen.getByLabelText("设定描述"), {
      target: { value: "炼气到化神的进阶框架" },
    });
    fireEvent.click(screen.getByRole("button", { name: "新增设定" }));

    fireEvent.change(screen.getByLabelText("地点名称"), {
      target: { value: "雷劫峰" },
    });
    fireEvent.change(screen.getByLabelText("地点类型"), {
      target: { value: "sacred_site" },
    });
    fireEvent.change(screen.getByLabelText("地点描述"), {
      target: { value: "元婴渡劫之地" },
    });
    fireEvent.change(screen.getByLabelText("上级地点"), {
      target: { value: "九霄大陆" },
    });
    fireEvent.click(screen.getByRole("button", { name: "新增地点/势力" }));

    fireEvent.change(screen.getByLabelText("历史事件"), {
      target: { value: "上古仙魔大战" },
    });
    fireEvent.change(screen.getByLabelText("时代"), {
      target: { value: "太古纪元" },
    });
    fireEvent.change(screen.getByLabelText("事件描述"), {
      target: { value: "仙魔两道分裂" },
    });
    fireEvent.click(screen.getByRole("button", { name: "新增历史事件" }));

    expect(onSubmitSetting).toHaveBeenCalledWith({
      name: "修仙体系",
      category: "power",
      description: "炼气到化神的进阶框架",
    });
    expect(onSubmitLocation).toHaveBeenCalledWith({
      name: "雷劫峰",
      location_type: "sacred_site",
      description: "元婴渡劫之地",
      parent_id: "九霄大陆",
    });
    expect(onSubmitTimelineEvent).toHaveBeenCalledWith({
      name: "上古仙魔大战",
      era: "太古纪元",
      description: "仙魔两道分裂",
    });
  });

  it("fills world setting fields from a default genre template", () => {
    const onSubmitSetting = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [],
          timeline: [],
          version: 1,
        }}
        onSubmitSetting={onSubmitSetting}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "应用模板 标准修仙体系" }));

    expect(screen.getByLabelText("设定名称")).toHaveProperty("value", "标准修仙体系");
    expect(screen.getByLabelText("设定类别")).toHaveProperty("value", "power");
    expect(screen.getByLabelText("设定描述")).toHaveProperty(
      "value",
      "炼气→筑基→金丹→元婴→化神，每一境界都需要资源、心性与劫数共同推进。",
    );

    fireEvent.click(screen.getByRole("button", { name: "新增设定" }));

    expect(onSubmitSetting).toHaveBeenCalledWith({
      name: "标准修仙体系",
      category: "power",
      description: "炼气→筑基→金丹→元婴→化神，每一境界都需要资源、心性与劫数共同推进。",
    });
  });

  it("requests deleting world bible entries by section and index", () => {
    const onDeleteEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [{ name: "修仙体系" }],
          rules: [{ description: "突破消耗寿命" }],
          locations: [{ name: "雷劫峰" }],
          timeline: [{ name: "上古仙魔大战" }],
          version: 1,
        }}
        onDeleteEntry={onDeleteEntry}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "删除设定 修仙体系" }));
    fireEvent.click(screen.getByRole("button", { name: "删除规则 突破消耗寿命" }));
    fireEvent.click(screen.getByRole("button", { name: "删除地点/势力 雷劫峰" }));
    fireEvent.click(screen.getByRole("button", { name: "删除历史事件 上古仙魔大战" }));

    expect(onDeleteEntry).toHaveBeenNthCalledWith(1, "settings", 0);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(2, "rules", 0);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(3, "locations", 0);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(4, "timeline", 0);
  });

  it("bulk deletes filtered world settings by original index", () => {
    const onDeleteEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [
            { category: "power", name: "修仙体系" },
            { category: "artifact", name: "天机盘" },
            { category: "artifact", name: "照妖镜" },
          ],
          rules: [],
          locations: [],
          timeline: [],
          version: 1,
        }}
        onDeleteEntry={onDeleteEntry}
      />,
    );

    fireEvent.change(screen.getByLabelText("筛选世界观条目"), {
      target: { value: "artifact" },
    });
    fireEvent.click(screen.getByRole("button", { name: "批量删除筛选设定" }));
    fireEvent.click(screen.getByRole("button", { name: "确认批量删除" }));

    expect(onDeleteEntry).toHaveBeenNthCalledWith(1, "settings", 2);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(2, "settings", 1);
  });

  it("bulk deletes filtered world bible entries across sections by original index", () => {
    const onDeleteEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [
            { category: "power", name: "修仙体系" },
            { category: "artifact", name: "天机盘" },
          ],
          rules: [
            { description: "突破消耗寿命" },
            { description: "天机盘不可离宗" },
            { description: "天机盘需掌门授权" },
          ],
          locations: [
            { name: "雷劫峰" },
            { name: "天机阁" },
          ],
          timeline: [
            { name: "上古仙魔大战" },
            { name: "天机盘失窃" },
          ],
          version: 1,
        }}
        onDeleteEntry={onDeleteEntry}
      />,
    );

    fireEvent.change(screen.getByLabelText("筛选世界观条目"), {
      target: { value: "天机" },
    });
    fireEvent.click(screen.getByRole("button", { name: "批量删除筛选条目" }));
    fireEvent.click(screen.getByRole("button", { name: "确认批量删除" }));

    expect(onDeleteEntry).toHaveBeenNthCalledWith(1, "settings", 1);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(2, "rules", 2);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(3, "rules", 1);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(4, "locations", 1);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(5, "timeline", 1);
  });

  it("previews and can cancel filtered bulk deletion before applying it", () => {
    const onDeleteEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [{ category: "artifact", name: "天机盘" }],
          rules: [{ description: "天机盘不可离宗" }],
          locations: [{ name: "天机阁" }],
          timeline: [{ name: "天机盘失窃" }],
          version: 1,
        }}
        onDeleteEntry={onDeleteEntry}
      />,
    );

    fireEvent.change(screen.getByLabelText("筛选世界观条目"), {
      target: { value: "天机" },
    });
    fireEvent.click(screen.getByRole("button", { name: "批量删除筛选条目" }));

    expect(screen.getByText("批量删除预览")).toBeTruthy();
    expect(screen.getByText("将删除 4 条筛选命中条目")).toBeTruthy();
    expect(screen.getByText("设定 1 条")).toBeTruthy();
    expect(screen.getByText("规则 1 条")).toBeTruthy();
    expect(screen.getByText("地点/势力 1 条")).toBeTruthy();
    expect(screen.getByText("历史事件 1 条")).toBeTruthy();
    expect(onDeleteEntry).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "取消批量删除" }));
    expect(screen.queryByText("批量删除预览")).toBeNull();
    expect(onDeleteEntry).not.toHaveBeenCalled();

    fireEvent.click(screen.getByRole("button", { name: "批量删除筛选条目" }));
    fireEvent.click(screen.getByRole("button", { name: "确认批量删除" }));

    expect(onDeleteEntry).toHaveBeenNthCalledWith(1, "settings", 0);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(2, "rules", 0);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(3, "locations", 0);
    expect(onDeleteEntry).toHaveBeenNthCalledWith(4, "timeline", 0);
  });

  it("offers undo after confirming a filtered bulk deletion", () => {
    const onDeleteEntry = vi.fn();
    const onUpdateEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [{ category: "artifact", name: "天机盘" }],
          rules: [],
          locations: [],
          timeline: [],
          version: 1,
        }}
        onDeleteEntry={onDeleteEntry}
        onUpdateEntry={onUpdateEntry}
      />,
    );

    fireEvent.change(screen.getByLabelText("筛选世界观条目"), {
      target: { value: "天机" },
    });
    fireEvent.click(screen.getByRole("button", { name: "批量删除筛选条目" }));
    fireEvent.click(screen.getByRole("button", { name: "确认批量删除" }));

    expect(screen.getByText(/可撤销 1 批/)).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "撤销批量删除" }));

    expect(onUpdateEntry).toHaveBeenCalledWith("settings", 0, {
      category: "artifact",
      name: "天机盘",
    });
    expect(screen.queryByText("最近批量删除 1 条世界观条目")).toBeNull();
  });

  it("undoes multiple confirmed bulk deletions in reverse order", () => {
    const onDeleteEntry = vi.fn();
    const onUpdateEntry = vi.fn();

    const { rerender } = render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [
            { category: "artifact", name: "天机盘" },
            { category: "power", name: "修仙体系" },
          ],
          rules: [],
          locations: [],
          timeline: [],
          version: 1,
        }}
        onDeleteEntry={onDeleteEntry}
        onUpdateEntry={onUpdateEntry}
      />,
    );

    fireEvent.change(screen.getByLabelText("筛选世界观条目"), {
      target: { value: "天机" },
    });
    fireEvent.click(screen.getByRole("button", { name: "批量删除筛选条目" }));
    fireEvent.click(screen.getByRole("button", { name: "确认批量删除" }));

    rerender(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [{ category: "power", name: "修仙体系" }],
          rules: [],
          locations: [],
          timeline: [],
          version: 2,
        }}
        onDeleteEntry={onDeleteEntry}
        onUpdateEntry={onUpdateEntry}
      />,
    );

    fireEvent.change(screen.getByLabelText("筛选世界观条目"), {
      target: { value: "修仙" },
    });
    fireEvent.click(screen.getByRole("button", { name: "批量删除筛选条目" }));
    fireEvent.click(screen.getByRole("button", { name: "确认批量删除" }));

    fireEvent.click(screen.getByRole("button", { name: "撤销批量删除" }));
    expect(onUpdateEntry).toHaveBeenNthCalledWith(1, "settings", 0, {
      category: "power",
      name: "修仙体系",
    });

    fireEvent.click(screen.getByRole("button", { name: "撤销批量删除" }));
    expect(onUpdateEntry).toHaveBeenNthCalledWith(2, "settings", 0, {
      category: "artifact",
      name: "天机盘",
    });
  });

  it("submits structured edits for a world bible setting", () => {
    const onUpdateEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [{ name: "修仙体系", category: "power", description: "旧描述" }],
          rules: [],
          locations: [],
          timeline: [],
          version: 1,
        }}
        onUpdateEntry={onUpdateEntry}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "编辑设定 修仙体系" }));
    expect(screen.getByText("编辑设定")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("编辑设定描述"), {
      target: { value: "炼气到化神" },
    });
    fireEvent.click(screen.getByRole("button", { name: "保存编辑" }));

    expect(onUpdateEntry).toHaveBeenCalledWith("settings", 0, {
      name: "修仙体系",
      category: "power",
      description: "炼气到化神",
    });
  });

  it("submits structured edits for a world bible rule", () => {
    const onUpdateEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [{ description: "突破消耗寿命", scope: "Hard", breakable: false }],
          locations: [],
          timeline: [],
          version: 1,
        }}
        onUpdateEntry={onUpdateEntry}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "编辑规则 突破消耗寿命" }));
    expect(screen.getByText("编辑世界规则")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("编辑规则描述"), {
      target: { value: "突破必须承受雷劫" },
    });
    fireEvent.change(screen.getByLabelText("编辑规则类型"), {
      target: { value: "Soft" },
    });
    fireEvent.click(screen.getByLabelText("编辑规则可打破"));
    fireEvent.click(screen.getByRole("button", { name: "保存编辑" }));

    expect(onUpdateEntry).toHaveBeenCalledWith("rules", 0, {
      description: "突破必须承受雷劫",
      scope: "Soft",
      breakable: true,
    });
  });

  it("submits structured edits for a world bible location", () => {
    const onUpdateEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [
            {
              name: "雷劫峰",
              location_type: "sacred_site",
              parent_id: "九霄大陆",
              description: "旧描述",
            },
          ],
          timeline: [],
          version: 1,
        }}
        onUpdateEntry={onUpdateEntry}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "编辑地点/势力 雷劫峰" }));
    expect(screen.getByText("编辑地点/势力")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("编辑地点描述"), {
      target: { value: "元婴渡劫之地" },
    });
    fireEvent.click(screen.getByRole("button", { name: "保存编辑" }));

    expect(onUpdateEntry).toHaveBeenCalledWith("locations", 0, {
      name: "雷劫峰",
      location_type: "sacred_site",
      description: "元婴渡劫之地",
      parent_id: "九霄大陆",
    });
  });

  it("submits structured edits for a world bible timeline event", () => {
    const onUpdateEntry = vi.fn();

    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [],
          timeline: [{ name: "上古仙魔大战", era: "太古纪元", description: "旧描述" }],
          version: 1,
        }}
        onUpdateEntry={onUpdateEntry}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "编辑历史事件 上古仙魔大战" }));
    expect(screen.getByText("编辑历史事件")).toBeTruthy();
    fireEvent.change(screen.getByLabelText("编辑事件描述"), {
      target: { value: "仙魔两道分裂" },
    });
    fireEvent.click(screen.getByRole("button", { name: "保存编辑" }));

    expect(onUpdateEntry).toHaveBeenCalledWith("timeline", 0, {
      name: "上古仙魔大战",
      era: "太古纪元",
      description: "仙魔两道分裂",
    });
  });

  it("shows conflict hints for rules with contradictory breakability", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [
            {
              scope: "Hard",
              description: "元婴渡劫必须在雷劫峰",
              breakable: false,
            },
            {
              scope: "Hard",
              description: "元婴渡劫必须在雷劫峰",
              breakable: true,
            },
          ],
          locations: [],
          timeline: [],
          version: 1,
        }}
      />,
    );

    expect(screen.getByText("规则冲突提示")).toBeTruthy();
    expect(screen.getByText("Hard 规则“元婴渡劫必须在雷劫峰”的可打破状态互相矛盾")).toBeTruthy();
  });

  it("shows an interactive location relationship graph", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [
            {
              id: "continent-1",
              name: "九霄大陆",
              location_type: "continent",
              description: "七大宗门割据",
            },
            {
              id: "peak-1",
              name: "雷劫峰",
              location_type: "sacred_site",
              parent_id: "continent-1",
              description: "元婴渡劫之地",
            },
            {
              id: "library-1",
              name: "藏经阁",
              location_type: "library",
              parent_id: "continent-1",
              description: "宗门典籍所在",
            },
          ],
          timeline: [],
          version: 1,
        }}
      />,
    );

    expect(screen.getByText("地点关系图")).toBeTruthy();
    expect(screen.getByText("九霄大陆 → 雷劫峰")).toBeTruthy();
    expect(screen.getByText("九霄大陆 下属 2 处")).toBeTruthy();
    expect(screen.getAllByText("雷劫峰 · sacred_site").length).toBeGreaterThan(0);
    expect(screen.getAllByText("藏经阁 · library").length).toBeGreaterThan(0);

    fireEvent.click(screen.getByRole("button", { name: "查看地点 雷劫峰" }));

    expect(screen.getByText("当前地点：雷劫峰")).toBeTruthy();
    expect(screen.getByText("上级地点：九霄大陆")).toBeTruthy();
    expect(screen.getAllByText("元婴渡劫之地").length).toBeGreaterThan(0);
  });

  it("switches location graph between tree and network layouts", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [
            {
              id: "continent-1",
              name: "九霄大陆",
              location_type: "continent",
            },
            {
              id: "peak-1",
              name: "雷劫峰",
              location_type: "sacred_site",
              parent_id: "continent-1",
            },
            {
              id: "altar-1",
              name: "引雷台",
              location_type: "altar",
              parent_id: "peak-1",
            },
          ],
          timeline: [],
          version: 1,
        }}
      />,
    );

    expect(screen.getByLabelText("地点分层图谱")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "网状图谱" }));

    expect(screen.getByLabelText("地点网状图谱")).toBeTruthy();
    expect(screen.getByText("九霄大陆 ↔ 雷劫峰")).toBeTruthy();
    expect(screen.getByText("雷劫峰 ↔ 引雷台")).toBeTruthy();

    fireEvent.click(screen.getByRole("button", { name: "树形图谱" }));

    expect(screen.getByLabelText("地点分层图谱")).toBeTruthy();
  });

  it("zooms and auto-arranges the location network graph", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [
            {
              id: "continent-1",
              name: "九霄大陆",
              location_type: "continent",
            },
            {
              id: "peak-1",
              name: "雷劫峰",
              location_type: "sacred_site",
              parent_id: "continent-1",
            },
            {
              id: "library-1",
              name: "藏经阁",
              location_type: "library",
              parent_id: "continent-1",
            },
            {
              id: "altar-1",
              name: "引雷台",
              location_type: "altar",
              parent_id: "peak-1",
            },
          ],
          timeline: [],
          version: 1,
        }}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "网状图谱" }));

    expect(screen.getByText("缩放 100%")).toBeTruthy();
    expect(screen.getByLabelText("地点网状图谱").getAttribute("data-layout-pass")).toBe("0");

    fireEvent.click(screen.getByRole("button", { name: "放大地点图谱" }));

    expect(screen.getByText("缩放 120%")).toBeTruthy();
    expect(screen.getByLabelText("地点网状图谱").getAttribute("data-zoom")).toBe("1.2");

    fireEvent.click(screen.getByRole("button", { name: "缩小地点图谱" }));

    expect(screen.getByText("缩放 100%")).toBeTruthy();
    expect(screen.getByLabelText("地点网状图谱").getAttribute("data-zoom")).toBe("1");

    fireEvent.click(screen.getByRole("button", { name: "自动整理地点图谱" }));

    expect(screen.getByLabelText("地点网状图谱").getAttribute("data-layout-pass")).toBe("1");
    expect(screen.getByRole("button", { name: "拖动地点节点 九霄大陆" }).getAttribute("data-x")).toBe("0");
    expect(screen.getByRole("button", { name: "拖动地点节点 九霄大陆" }).getAttribute("data-y")).toBe("0");
    expect(screen.getByRole("button", { name: "拖动地点节点 雷劫峰" }).getAttribute("data-x")).toBe("180");
    expect(screen.getByRole("button", { name: "拖动地点节点 雷劫峰" }).getAttribute("data-y")).toBe("0");
    expect(screen.getByRole("button", { name: "拖动地点节点 藏经阁" }).getAttribute("data-x")).toBe("180");
    expect(screen.getByRole("button", { name: "拖动地点节点 藏经阁" }).getAttribute("data-y")).toBe("128");
    expect(screen.getByRole("button", { name: "拖动地点节点 引雷台" }).getAttribute("data-x")).toBe("360");
    expect(screen.getByRole("button", { name: "拖动地点节点 引雷台" }).getAttribute("data-y")).toBe("0");
  });

  it("force-arranges the location network graph around linked nodes", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [
            {
              id: "continent-1",
              name: "九霄大陆",
              location_type: "continent",
            },
            {
              id: "peak-1",
              name: "雷劫峰",
              location_type: "sacred_site",
              parent_id: "continent-1",
            },
            {
              id: "library-1",
              name: "藏经阁",
              location_type: "library",
              parent_id: "continent-1",
            },
            {
              id: "altar-1",
              name: "引雷台",
              location_type: "altar",
              parent_id: "peak-1",
            },
          ],
          timeline: [],
          version: 1,
        }}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "网状图谱" }));
    fireEvent.click(screen.getByRole("button", { name: "力导向整理地点图谱" }));

    expect(screen.getByLabelText("地点网状图谱").getAttribute("data-layout-pass")).toBe("1");
    expect(screen.getByRole("button", { name: "拖动地点节点 九霄大陆" }).getAttribute("data-x")).toBe("0");
    expect(screen.getByRole("button", { name: "拖动地点节点 九霄大陆" }).getAttribute("data-y")).toBe("0");
    expect(screen.getByRole("button", { name: "拖动地点节点 雷劫峰" }).getAttribute("data-x")).toBe("160");
    expect(screen.getByRole("button", { name: "拖动地点节点 雷劫峰" }).getAttribute("data-y")).toBe("-60");
    expect(screen.getByRole("button", { name: "拖动地点节点 藏经阁" }).getAttribute("data-x")).toBe("160");
    expect(screen.getByRole("button", { name: "拖动地点节点 藏经阁" }).getAttribute("data-y")).toBe("60");
    expect(screen.getByRole("button", { name: "拖动地点节点 引雷台" }).getAttribute("data-x")).toBe("320");
    expect(screen.getByRole("button", { name: "拖动地点节点 引雷台" }).getAttribute("data-y")).toBe("-60");
  });

  it("drags location nodes inside the network graph", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [
            {
              id: "continent-1",
              name: "九霄大陆",
              location_type: "continent",
            },
            {
              id: "peak-1",
              name: "雷劫峰",
              location_type: "sacred_site",
              parent_id: "continent-1",
            },
          ],
          timeline: [],
          version: 1,
        }}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "网状图谱" }));

    const node = screen.getByRole("button", { name: "拖动地点节点 雷劫峰" });
    expect(node.getAttribute("data-x")).toBe("0");
    expect(node.getAttribute("data-y")).toBe("0");

    fireEvent.pointerDown(node, { clientX: 100, clientY: 100 });
    fireEvent.pointerMove(window, { clientX: 148, clientY: 132 });
    fireEvent.pointerUp(window);

    expect(node.getAttribute("data-x")).toBe("48");
    expect(node.getAttribute("data-y")).toBe("32");
    expect(screen.getByText("坐标 48,32")).toBeTruthy();
  });

  it("loads location graph coordinates from world bible data", () => {
    render(
      <WorldBibleEditor
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [
            {
              id: "peak-1",
              name: "雷劫峰",
              location_type: "sacred_site",
              graph_position: { x: 72, y: 44 },
            },
          ],
          timeline: [],
          version: 1,
        }}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "网状图谱" }));

    const node = screen.getByRole("button", { name: "拖动地点节点 雷劫峰" });
    expect(node.getAttribute("data-x")).toBe("72");
    expect(node.getAttribute("data-y")).toBe("44");
    expect(screen.getByText("坐标 72,44")).toBeTruthy();
  });

  it("syncs dragged location node coordinates through world bible updates", () => {
    const onUpdateEntry = vi.fn();
    render(
      <WorldBibleEditor
        onUpdateEntry={onUpdateEntry}
        worldBible={{
          novel_id: "novel-1",
          settings: [],
          rules: [],
          locations: [
            {
              id: "peak-1",
              name: "雷劫峰",
              location_type: "sacred_site",
            },
          ],
          timeline: [],
          version: 1,
        }}
      />,
    );

    fireEvent.click(screen.getByRole("button", { name: "网状图谱" }));
    const node = screen.getByRole("button", { name: "拖动地点节点 雷劫峰" });
    fireEvent.pointerDown(node, { clientX: 100, clientY: 100 });
    fireEvent.pointerMove(window, { clientX: 148, clientY: 132 });
    fireEvent.pointerUp(window);

    expect(onUpdateEntry).toHaveBeenCalledWith("locations", 0, {
      id: "peak-1",
      name: "雷劫峰",
      location_type: "sacred_site",
      graph_position: { x: 48, y: 32 },
    });
  });

  it("persists dragged location node coordinates across renders", () => {
    const worldBible = {
      novel_id: "novel-1",
      settings: [],
      rules: [],
      locations: [
        {
          id: "continent-1",
          name: "九霄大陆",
          location_type: "continent",
        },
        {
          id: "peak-1",
          name: "雷劫峰",
          location_type: "sacred_site",
          parent_id: "continent-1",
        },
      ],
      timeline: [],
      version: 1,
    };
    const { unmount } = render(<WorldBibleEditor worldBible={worldBible} />);

    fireEvent.click(screen.getByRole("button", { name: "网状图谱" }));
    const node = screen.getByRole("button", { name: "拖动地点节点 雷劫峰" });
    fireEvent.pointerDown(node, { clientX: 100, clientY: 100 });
    fireEvent.pointerMove(window, { clientX: 160, clientY: 140 });
    fireEvent.pointerUp(window);
    unmount();

    render(<WorldBibleEditor worldBible={worldBible} />);
    fireEvent.click(screen.getByRole("button", { name: "网状图谱" }));

    const restoredNode = screen.getByRole("button", { name: "拖动地点节点 雷劫峰" });
    expect(restoredNode.getAttribute("data-x")).toBe("60");
    expect(restoredNode.getAttribute("data-y")).toBe("40");
    expect(screen.getByText("坐标 60,40")).toBeTruthy();
  });
});
