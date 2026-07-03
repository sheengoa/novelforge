import { describe, expect, it } from "vitest";

import { parseCharacterFieldConflict } from "./characterChange";

describe("characterChange", () => {
  it("parses backend relationship conflict field values", () => {
    expect(
      parseCharacterFieldConflict("关系字段冲突：顾青 已记录为“仇敌”，候选为“扶住”"),
    ).toEqual([
      {
        category: "关系字段",
        field: "顾青",
        currentValue: "仇敌",
        candidateValue: "扶住",
        raw: "关系字段冲突：顾青 已记录为“仇敌”，候选为“扶住”",
      },
    ]);
  });

  it("parses dormant status conflicts", () => {
    expect(parseCharacterFieldConflict("人物当前为休眠状态，新的章节抽取仍包含出场或关系更新")).toEqual([
      {
        category: "生命状态",
        field: "生命状态",
        currentValue: "休眠",
        candidateValue: "仍有出场或关系更新",
        raw: "人物当前为休眠状态，新的章节抽取仍包含出场或关系更新",
      },
    ]);
  });

  it("parses generic character field conflict values", () => {
    expect(
      parseCharacterFieldConflict("人物字段冲突：阵营 已记录为“玄天宗”，候选为“魔道盟”"),
    ).toEqual([
      {
        category: "人物字段",
        field: "阵营",
        currentValue: "玄天宗",
        candidateValue: "魔道盟",
        raw: "人物字段冲突：阵营 已记录为“玄天宗”，候选为“魔道盟”",
      },
    ]);
  });

  it("parses nested character field conflict paths", () => {
    expect(
      parseCharacterFieldConflict(
        "人物字段冲突：relationships.顾青.status 已记录为“仇敌”，候选为“盟友”",
      ),
    ).toEqual([
      {
        category: "嵌套字段",
        field: "relationships.顾青.status",
        currentValue: "仇敌",
        candidateValue: "盟友",
        raw: "人物字段冲突：relationships.顾青.status 已记录为“仇敌”，候选为“盟友”",
      },
    ]);
  });

  it("expands nested object character field conflicts into leaf comparisons", () => {
    expect(
      parseCharacterFieldConflict(
        '人物字段冲突：relationships.顾青 已记录为“{"status":"仇敌","trust":2}”，候选为“{"status":"盟友","trust":5,"bond":"灰桥救援"}”',
      ),
    ).toEqual([
      {
        category: "嵌套字段",
        field: "relationships.顾青.bond",
        currentValue: "（缺失）",
        candidateValue: "灰桥救援",
        raw: '人物字段冲突：relationships.顾青 已记录为“{"status":"仇敌","trust":2}”，候选为“{"status":"盟友","trust":5,"bond":"灰桥救援"}”',
      },
      {
        category: "嵌套字段",
        field: "relationships.顾青.status",
        currentValue: "仇敌",
        candidateValue: "盟友",
        raw: '人物字段冲突：relationships.顾青 已记录为“{"status":"仇敌","trust":2}”，候选为“{"status":"盟友","trust":5,"bond":"灰桥救援"}”',
      },
      {
        category: "嵌套字段",
        field: "relationships.顾青.trust",
        currentValue: "2",
        candidateValue: "5",
        raw: '人物字段冲突：relationships.顾青 已记录为“{"status":"仇敌","trust":2}”，候选为“{"status":"盟友","trust":5,"bond":"灰桥救援"}”',
      },
    ]);
  });

  it("expands nested array character field conflicts into indexed comparisons", () => {
    expect(
      parseCharacterFieldConflict(
        '人物字段冲突：profile.aliases 已记录为“["少主","剑修"]”，候选为“["少主","阵师","宗门叛徒"]”',
      ),
    ).toEqual([
      {
        category: "嵌套字段",
        field: "profile.aliases[1]",
        currentValue: "剑修",
        candidateValue: "阵师",
        raw: '人物字段冲突：profile.aliases 已记录为“["少主","剑修"]”，候选为“["少主","阵师","宗门叛徒"]”',
      },
      {
        category: "嵌套字段",
        field: "profile.aliases[2]",
        currentValue: "（缺失）",
        candidateValue: "宗门叛徒",
        raw: '人物字段冲突：profile.aliases 已记录为“["少主","剑修"]”，候选为“["少主","阵师","宗门叛徒"]”',
      },
    ]);
  });
});
