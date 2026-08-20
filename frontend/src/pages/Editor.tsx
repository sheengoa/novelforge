import { useEffect, useState } from "react";
import {
  ArrowRight,
  Download,
  FilePenLine,
  MoreHorizontal,
  RotateCcw,
  Save,
  SendHorizonal,
  Settings2,
  XCircle,
} from "lucide-react";

import { ChapterPromisePanel } from "../components/ChapterPromisePanel";
import { SceneBoard } from "../components/SceneBoard";
import { TaskStatusBar } from "../components/TaskStatusBar";
import {
  SeriesWorkbench,
  type AgentQuickReply,
  type ManuscriptAnnotation,
  type RelatedWorldRule,
  type RevisionDiffHunk,
  type SendAgentMessagePayload,
  type WorkbenchCharacter,
  type WorkbenchCharacterRelationship,
  type WorkbenchHook,
  type WorkbenchOutlineNode,
} from "../components/SeriesWorkbench";
import {
  applyRevisionHunk,
  cancelJob,
  getMasterOutline,
  getNovelSettings,
  getSceneDraft,
  getWorldBible,
  getWorkbenchSnapshot,
  getGuidedSetupDraft,
  createCharacter,
  listCharacters,
  listChapters,
  listInterventions,
  createRevisionRepairJob,
  completeGuidedSetup,
  deferGuidedSetupCrossValidation,
  upsertGuidedSetupDraft,
  recoverDraftConflict,
  produceNextChapterPlan,
  resolveIntervention,
  retryJob,
  saveSceneDraft,
  startGeneratePreview,
  startV2ChapterWrite,
  upsertNovelSettings,
  upsertWorldBible,
  type CharacterResponse,
  type CrossEntityFinding,
  type GuidedSetupRequest,
  type ChapterAnnotation,
  type MasterOutlineResponse,
  type ProduceNextChapterResponse,
  type WorldBibleResponse,
} from "../api/client";
import { formatSaveState, formatStatus, useI18n, type TranslationKey } from "../i18n";
import { editorScenes, useEditorStore } from "../stores/editorStore";
import { useSessionStore } from "../stores/sessionStore";
import {
  type CharacterFieldConflict,
  characterChangeConflictsFromDescription,
  characterChangeDetailFromDescription,
  groupCharacterConflicts,
} from "../utils/characterChange";

type LocalizedMessage = {
  key: TranslationKey;
};

type CharacterConflictResolution = "keep_existing" | "use_candidate";

type WordCountTarget = {
  min: number;
  max: number;
};

type GuidedInterviewDraft = {
  premise?: string;
  characters?: string;
  world?: string;
  arcDecision?: string;
};

type GuidedInterviewStep = "premise" | "characters" | "world" | "arcs";

const DEFAULT_WORD_COUNT_TARGET: WordCountTarget = { min: 7000, max: 10000 };
const WORD_COUNT_TARGET_STORAGE_KEY = "novelforge.editor.defaultWordCountTarget";
const DIRECTOR_QUICK_REPLIES: AgentQuickReply[] = [
  {
    id: "outline-next",
    label: "展开下一章大纲",
    value: "/outline 展开下一章场景大纲",
  },
  {
    id: "guided-setup",
    label: "总纲创建引导",
    value: "/guide start",
  },
  {
    id: "guide-xianxia",
    label: "修仙升级流",
    value: "/guide 修仙升级流",
  },
  {
    id: "guide-urban",
    label: "都市逆袭",
    value: "/guide 都市逆袭",
  },
  {
    id: "guide-mystery",
    label: "悬疑探案",
    value: "/guide 悬疑探案",
  },
  {
    id: "guide-apocalypse",
    label: "末世求生",
    value: "/guide 末世求生",
  },
  {
    id: "revise-quote",
    label: "返修引用段落",
    value: "/revise 把引用段落改得更克制",
  },
  {
    id: "chapter-intent",
    label: "补充本章意图",
    value: "本章要强化主角目标、阻力和代价。",
  },
];
const GUIDE_PREMISE_QUICK_REPLIES: AgentQuickReply[] = [
  {
    id: "guide-premise-xianxia",
    label: "废柴少年获得奇遇",
    value: "废柴少年获得奇遇，一步步踏上巅峰。",
  },
  {
    id: "guide-premise-rebirth",
    label: "重生改写遗憾",
    value: "主角重生回到过去，改写所有遗憾。",
  },
  {
    id: "guide-premise-apocalypse",
    label: "末世建立文明",
    value: "在末世中建立文明，却发现世界的真相。",
  },
  {
    id: "guide-ending-peak",
    label: "站在世界之巅",
    value: "结局希望主角站在世界之巅，让所有人仰望。",
  },
];
const GUIDE_CHARACTER_QUICK_REPLIES: AgentQuickReply[] = [
  {
    id: "guide-character-force",
    label: "强大敌对势力",
    value: "最大的对抗力量来自一个强大的敌对势力。",
  },
  {
    id: "guide-character-shadow",
    label: "主角黑暗面",
    value: "真正的反派是主角内心的黑暗面。",
  },
  {
    id: "guide-character-mentor",
    label: "神秘导师",
    value: "还需要一个神秘导师人物推动主角成长。",
  },
  {
    id: "guide-character-companion",
    label: "青梅伙伴",
    value: "加入一个从小一起长大的伙伴作为重要关系线。",
  },
];
const GUIDE_WORLD_QUICK_REPLIES: AgentQuickReply[] = [
  {
    id: "guide-world-xianxia",
    label: "标准修仙体系",
    value: "力量体系采用标准修仙：炼气、筑基、金丹、元婴、化神。",
  },
  {
    id: "guide-world-reiki",
    label: "灵气复苏体系",
    value: "世界规则是灵气复苏，凡人在灵气潮汐中觉醒异能。",
  },
  {
    id: "guide-world-bloodline",
    label: "血脉觉醒体系",
    value: "力量来自血脉浓度和觉醒程度。",
  },
  {
    id: "guide-world-sects",
    label: "宗门割据",
    value: "地理格局是宗门林立，以实力划分领地。",
  },
];
const GUIDE_ARC_QUICK_REPLIES: AgentQuickReply[] = [
  {
    id: "guide-arc-confirm",
    label: "看起来不错，确认",
    value: "看起来不错，确认。",
  },
  {
    id: "guide-arc-adjust-second",
    label: "调整第二卷",
    value: "调整第二卷的结构，让中段冲突更复杂。",
  },
  {
    id: "guide-arc-add-volume",
    label: "增加一卷",
    value: "增加一卷，插入在第二卷和第三卷之间。",
  },
  {
    id: "guide-arc-custom",
    label: "自定义修改",
    value: "我想自定义调整弧结构：",
  },
];
const GUIDE_CROSS_VALIDATION_QUICK_REPLIES: AgentQuickReply[] = [
  {
    id: "guide-cross-create-guardian",
    label: "创建一个护法者人物",
    value: "创建一个护法者人物，用来见证传承并承担后续剧情功能。",
  },
  {
    id: "guide-cross-adjust-rule",
    label: "修改传承规则",
    value: "修改传承规则，允许无见证传承，但必须写出额外代价。",
  },
  {
    id: "guide-cross-defer",
    label: "后续再处理",
    value: "后续再处理，先继续推进总纲。",
  },
];

function isValidWordCountTarget(value: unknown): value is WordCountTarget {
  if (!isRecord(value)) {
    return false;
  }

  const min = value.min;
  const max = value.max;

  return (
    Number.isInteger(min) &&
    Number.isInteger(max) &&
    typeof min === "number" &&
    typeof max === "number" &&
    min > 0 &&
    max >= min
  );
}

function loadDefaultWordCountTarget(): WordCountTarget {
  if (typeof window === "undefined") {
    return DEFAULT_WORD_COUNT_TARGET;
  }

  try {
    const stored = window.localStorage.getItem(WORD_COUNT_TARGET_STORAGE_KEY);
    const parsed = stored ? JSON.parse(stored) : null;
    return isValidWordCountTarget(parsed) ? parsed : DEFAULT_WORD_COUNT_TARGET;
  } catch {
    return DEFAULT_WORD_COUNT_TARGET;
  }
}

function guidedSetupRequestForPrompt(prompt: string): GuidedSetupRequest {
  if (prompt.includes("末世")) {
    return {
      premise: "幸存者在废墟中建立据点并揭开灾变真相",
      ending_anchor: "重建文明并公开世界真相",
      characters: [
        {
          name: "周祁",
          aliases: [],
          role: "protagonist",
          traits: ["冷静", "重视秩序"],
          relationships: [],
          arc_stage: "survival",
          arc_beats: [],
          rule_bindings: [{ rule_id: "rule-1", binding_type: "cost", notes: "资源选择必须有代价" }],
          first_appearance_chapter: 1,
          status: "active",
        },
      ],
      world_bible: {
        settings: [{ kind: "survival", name: "末世生存规则", scarcity: "water-food-medicine" }],
        rules: [
          {
            id: "rule-1",
            description: "资源消耗必须付出明确代价",
            scope: "Hard",
            breakable: false,
          },
        ],
        locations: [{ id: "loc-1", name: "废墟据点", kind: "settlement" }],
        timeline: [{ era: "灾变第 0 天", event: "城市基础设施崩溃，幸存者开始聚集" }],
      },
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
        {
          index: 2,
          title: "秩序重建",
          summary: "处理内部背叛和外部威胁",
          chapter_range_start: 16,
          chapter_range_end: 30,
          status: "Draft",
          beats: [],
        },
        {
          index: 3,
          title: "真相公开",
          summary: "揭开灾变源头并重建文明",
          chapter_range_start: 31,
          chapter_range_end: 45,
          status: "Draft",
          beats: [],
        },
      ],
    };
  }

  if (prompt.includes("都市")) {
    return {
      premise: "被轻视的普通人获得金手指后逆袭都市权力场",
      ending_anchor: "守住底线并建立自己的商业版图",
      characters: [
        {
          name: "顾言",
          aliases: [],
          role: "protagonist",
          traits: ["隐忍", "精于判断"],
          relationships: [],
          arc_stage: "rise",
          arc_beats: [],
          rule_bindings: [],
          first_appearance_chapter: 1,
          status: "active",
        },
      ],
      world_bible: {
        settings: [{ kind: "urban", name: "都市金手指规则" }],
        rules: [{ id: "rule-1", description: "金手指能力不能无代价解决所有冲突", scope: "Hard" }],
        locations: [{ id: "loc-1", name: "海城", kind: "city" }],
        timeline: [],
      },
      arcs: [
        {
          index: 1,
          title: "低谷翻盘",
          summary: "从被轻视到获得第一桶金",
          chapter_range_start: 1,
          chapter_range_end: 15,
          status: "Draft",
          beats: [],
        },
        {
          index: 2,
          title: "资本暗战",
          summary: "进入更高层级的商业博弈",
          chapter_range_start: 16,
          chapter_range_end: 30,
          status: "Draft",
          beats: [],
        },
        {
          index: 3,
          title: "自立秩序",
          summary: "击败对手并建立自己的规则",
          chapter_range_start: 31,
          chapter_range_end: 45,
          status: "Draft",
          beats: [],
        },
      ],
    };
  }

  if (prompt.includes("悬疑")) {
    return {
      premise: "调查者追查连环案件时发现真相指向自己过去",
      ending_anchor: "揭开主谋身份并完成自我和解",
      characters: [
        {
          name: "沈知白",
          aliases: [],
          role: "protagonist",
          traits: ["敏锐", "偏执"],
          relationships: [],
          arc_stage: "investigation",
          arc_beats: [],
          rule_bindings: [],
          first_appearance_chapter: 1,
          status: "active",
        },
      ],
      world_bible: {
        settings: [{ kind: "mystery", name: "悬疑线索规则" }],
        rules: [{ id: "rule-1", description: "关键线索必须在揭示前完成公平埋设", scope: "Hard" }],
        locations: [{ id: "loc-1", name: "旧城区", kind: "district" }],
        timeline: [],
      },
      arcs: [
        {
          index: 1,
          title: "第一具尸体",
          summary: "案件出现并建立核心谜面",
          chapter_range_start: 1,
          chapter_range_end: 15,
          status: "Draft",
          beats: [],
        },
        {
          index: 2,
          title: "错误嫌疑人",
          summary: "线索反转并暴露调查者过去",
          chapter_range_start: 16,
          chapter_range_end: 30,
          status: "Draft",
          beats: [],
        },
        {
          index: 3,
          title: "真凶回声",
          summary: "所有伏笔收束到最终真相",
          chapter_range_start: 31,
          chapter_range_end: 45,
          status: "Draft",
          beats: [],
        },
      ],
    };
  }

  return {
    premise: "林越被家族抛弃后觉醒封印灵根",
    ending_anchor: "站在九霄之巅",
    characters: [
      {
        name: "林越",
        aliases: [],
        role: "protagonist",
        traits: ["骄傲", "外冷内热", "在意认可"],
        relationships: [],
        arc_stage: "awakening",
        arc_beats: [],
        rule_bindings: [{ rule_id: "rule-1", binding_type: "cost", notes: "突破需付出寿命" }],
        first_appearance_chapter: 1,
        status: "active",
      },
    ],
    world_bible: {
      settings: [{ kind: "power", name: "标准修仙体系", levels: ["炼气", "筑基", "金丹", "元婴", "化神"] }],
      rules: [
        {
          id: "rule-1",
          description: "被封印的灵根如果强行突破，会消耗寿命",
          scope: "Hard",
          breakable: true,
          break_condition: "必须明确写出寿命代价",
        },
      ],
      locations: [{ id: "loc-1", name: "九霄大陆", kind: "continent" }],
      timeline: [{ era: "故事开始前", event: "七大修仙宗门割据九霄大陆" }],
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
      {
        index: 2,
        title: "逆命而行",
        summary: "传承代价显现到身份暴露",
        chapter_range_start: 16,
        chapter_range_end: 30,
        status: "Draft",
        beats: [],
      },
      {
        index: 3,
        title: "九霄之巅",
        summary: "复仇之路到站在巅峰",
        chapter_range_start: 31,
        chapter_range_end: 45,
        status: "Draft",
        beats: [],
      },
    ],
  };
}

function guidedSetupRequestFromInterview(draft: GuidedInterviewDraft): GuidedSetupRequest {
  const base = guidedSetupRequestForPrompt(draft.world ?? draft.premise ?? "");
  const premise = draft.premise?.trim() || base.premise;
  const characterAnswer = draft.characters?.trim();
  const worldAnswer = draft.world?.trim();

  return {
    ...base,
    premise,
    characters: [
      {
        name: "主角",
        aliases: [],
        role: "protagonist",
        traits: characterAnswer ? [characterAnswer] : ["待定"],
        relationships: [],
        arc_stage: "guided",
        arc_beats: [],
        rule_bindings: [],
        first_appearance_chapter: 1,
        status: "active",
      },
    ],
    world_bible: {
      settings: [
        {
          kind: "guided_interview",
          name: worldAnswer || "待补充世界观",
        },
      ],
      rules: [
        {
          id: "rule-1",
          description: worldAnswer || "待补充世界规则",
          scope: "Hard",
        },
      ],
      locations: base.world_bible.locations,
      timeline: base.world_bible.timeline,
    },
  };
}

function guidedInterviewDraftFromRecord(value: Record<string, unknown>): GuidedInterviewDraft {
  return {
    premise: typeof value.premise === "string" ? value.premise : undefined,
    characters: typeof value.characters === "string" ? value.characters : undefined,
    world: typeof value.world === "string" ? value.world : undefined,
    arcDecision: typeof value.arcDecision === "string" ? value.arcDecision : undefined,
  };
}

function saveDefaultWordCountTarget(target: WordCountTarget) {
  if (typeof window === "undefined") {
    return;
  }

  window.localStorage.setItem(WORD_COUNT_TARGET_STORAGE_KEY, JSON.stringify(target));
}

function countManuscriptWords(text: string): number {
  return text.replace(/\s/g, "").length;
}

function formatElapsedTime(startedAt: number | undefined, completedAt: number): string {
  if (startedAt === undefined) {
    return "未知";
  }

  const seconds = Math.max(0, Math.round((completedAt - startedAt) / 1000));
  if (seconds < 60) {
    return `${seconds} 秒`;
  }

  const minutes = Math.floor(seconds / 60);
  const remainingSeconds = seconds % 60;
  return remainingSeconds === 0
    ? `${minutes} 分钟`
    : `${minutes} 分钟 ${remainingSeconds} 秒`;
}

function isManuscriptAnnotationSeverity(
  severity: string,
): severity is ManuscriptAnnotation["severity"] {
  return (
    severity === "fatal" ||
    severity === "important" ||
    severity === "world_rule" ||
    severity === "suggestion"
  );
}

function manuscriptAnnotationFromChapter(
  annotation: ChapterAnnotation,
): ManuscriptAnnotation {
  return {
    id: annotation.id,
    start: annotation.start_char,
    end: annotation.end_char,
    severity: isManuscriptAnnotationSeverity(annotation.severity)
      ? annotation.severity
      : "suggestion",
    agent: annotation.agent,
    message: annotation.message,
    suggestion: annotation.suggestion ?? undefined,
  };
}

function mergeManuscriptAnnotations(
  storedAnnotations: ManuscriptAnnotation[],
  realtimeAnnotations: ManuscriptAnnotation[],
): ManuscriptAnnotation[] {
  if (realtimeAnnotations.length === 0) {
    return storedAnnotations;
  }

  const merged = new Map<string, ManuscriptAnnotation>();
  storedAnnotations.forEach((annotation) => merged.set(annotation.id, annotation));
  realtimeAnnotations.forEach((annotation) => merged.set(annotation.id, annotation));
  return Array.from(merged.values());
}

function formatPlanStages(stages: string[]): string {
  return stages.length > 0 ? stages.join(" -> ") : "暂无阶段";
}

function characterFieldConflictKey(conflict: CharacterFieldConflict) {
  return [
    conflict.category,
    conflict.field,
    conflict.currentValue,
    conflict.candidateValue,
    conflict.raw,
  ].join("\u0000");
}

const planningInterventionPoints = new Set([
  "master_outline",
  "outline_expansion",
  "pacing_allocation",
  "plotline_scheduling",
]);

function isPlanningIntervention(point: string | undefined) {
  return point ? planningInterventionPoints.has(point) : false;
}

type OutlineTargetOption = {
  value: string;
  label: string;
};

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === "object" && value !== null;
}

function worldRuleIdFromConstraint(constraint: unknown): string | null {
  if (!isRecord(constraint)) {
    return null;
  }

  const rawKind = typeof constraint.kind === "string" ? constraint.kind : "";
  if (rawKind.startsWith("WorldRule(") && rawKind.endsWith(")")) {
    return rawKind.slice("WorldRule(".length, -1);
  }

  if (rawKind === "WorldRule" && typeof constraint.id === "string") {
    return constraint.id;
  }

  if (rawKind === "WorldRule" && typeof constraint.rule_id === "string") {
    return constraint.rule_id;
  }

  return null;
}

function worldRuleFromValue(rule: unknown): RelatedWorldRule | null {
  if (!isRecord(rule) || typeof rule.description !== "string") {
    return null;
  }

  return {
    id: typeof rule.id === "string" ? rule.id : undefined,
    description: rule.description,
    scope: typeof rule.scope === "string" ? rule.scope : undefined,
    breakable: typeof rule.breakable === "boolean" ? rule.breakable : undefined,
  };
}

function worldRulesFromSnapshot(value: unknown): RelatedWorldRule[] {
  return Array.isArray(value)
    ? value
        .map(worldRuleFromValue)
        .filter((rule): rule is RelatedWorldRule => rule !== null)
    : [];
}

function workbenchCharactersFromSnapshot(value: unknown): WorkbenchCharacter[] {
  if (!Array.isArray(value)) {
    return [];
  }

  return value.flatMap((character) => {
    if (!isRecord(character) || typeof character.id !== "string" || typeof character.name !== "string") {
      return [];
    }
    const relationships = Array.isArray(character.relationships)
      ? character.relationships.flatMap((relationship): WorkbenchCharacterRelationship[] => {
          if (!isRecord(relationship) || typeof relationship.target !== "string") {
            return [];
          }
          return [
            {
              target: relationship.target,
              type: typeof relationship.type === "string" ? relationship.type : undefined,
              description:
                typeof relationship.description === "string"
                  ? relationship.description
                  : undefined,
            },
          ];
        })
      : [];

    return [
      {
        id: character.id,
        name: character.name,
        role: typeof character.role === "string" ? character.role : undefined,
        status: typeof character.status === "string" ? character.status : undefined,
        relationships,
      },
    ];
  });
}

function workbenchHooksFromSnapshot(value: unknown): WorkbenchHook[] {
  if (!Array.isArray(value)) {
    return [];
  }

  return value.flatMap((plotline) => {
    if (!isRecord(plotline) || typeof plotline.id !== "string" || typeof plotline.name !== "string") {
      return [];
    }
    return [
      {
        id: plotline.id,
        description: plotline.name,
        status: typeof plotline.status === "string" ? plotline.status : undefined,
      },
    ];
  });
}

function relatedWorldRulesForChapter(
  outline: MasterOutlineResponse,
  worldBible: WorldBibleResponse,
  chapterNumber: number | null,
): RelatedWorldRule[] {
  if (chapterNumber === null) {
    return [];
  }

  const ruleIds = new Set<string>();
  for (const arc of outline.arcs) {
    for (const beat of arc.beats) {
      if (beat.chapter_slot !== chapterNumber) {
        continue;
      }

      for (const constraint of beat.constraints) {
        const ruleId = worldRuleIdFromConstraint(constraint);
        if (ruleId) {
          ruleIds.add(ruleId);
        }
      }
    }
  }

  if (ruleIds.size === 0) {
    return [];
  }

  return worldBible.rules
    .map(worldRuleFromValue)
    .filter((rule): rule is RelatedWorldRule => Boolean(rule))
    .filter((rule) => rule.id !== undefined && ruleIds.has(rule.id));
}

function chapterBeats(outline: MasterOutlineResponse, chapterNumber: number | null) {
  if (chapterNumber === null) {
    return [];
  }

  return outline.arcs.flatMap((arc) =>
    arc.beats
      .filter((beat) => beat.chapter_slot === chapterNumber)
      .map((beat, index) => ({
        arc,
        beat,
        index,
      })),
  );
}

function textField(value: unknown, keys: string[]): string | undefined {
  if (!isRecord(value)) {
    return undefined;
  }

  for (const key of keys) {
    const field = value[key];
    if (typeof field === "string" && field.trim()) {
      return field;
    }
  }

  return undefined;
}

function outlineNodesForChapter(
  outline: MasterOutlineResponse,
  chapterNumber: number | null,
): WorkbenchOutlineNode[] {
  return chapterBeats(outline, chapterNumber).map(({ arc, beat, index }) => ({
    id: `${arc.index}-${beat.sort_order}-${index}`,
    title: beat.summary || `${arc.title} / Beat ${index + 1}`,
    summary: beat.beat_type,
    status: beat.anchored ? "anchored" : "floating",
  }));
}

function hooksForChapter(
  outline: MasterOutlineResponse,
  chapterNumber: number | null,
): WorkbenchHook[] {
  return chapterBeats(outline, chapterNumber).flatMap(({ arc, beat, index }) =>
    beat.foreshadowing
      .map((item, itemIndex): WorkbenchHook | null => {
        const description =
          textField(item, ["description", "summary", "name", "label"]) ??
          (typeof item === "string" ? item : "");
        if (!description) {
          return null;
        }

        return {
          id: `${arc.index}-${beat.sort_order}-${index}-${itemIndex}`,
          description,
          status: textField(item, ["status", "state"]),
        };
      })
      .filter((hook): hook is WorkbenchHook => Boolean(hook)),
  );
}

function characterRefKey(ref: unknown): string | null {
  if (typeof ref === "string") {
    return ref;
  }

  return textField(ref, ["id", "character_id", "name", "descriptor"]) ?? null;
}

function characterRelationshipsForWorkbench(
  relationships: unknown[],
  characterNameById: Map<string, string>,
): WorkbenchCharacterRelationship[] {
  return relationships
    .map((relationship): WorkbenchCharacterRelationship | null => {
      if (!isRecord(relationship)) {
        return null;
      }

      const rawTarget = textField(relationship, ["target", "target_id", "character_id", "name"]);
      if (!rawTarget) {
        return null;
      }

      return {
        target: characterNameById.get(rawTarget) ?? rawTarget,
        type: textField(relationship, ["type", "relation", "kind"]),
        description: textField(relationship, ["description", "notes", "summary", "evidence"]),
      };
    })
    .filter((relationship): relationship is WorkbenchCharacterRelationship => Boolean(relationship));
}

function charactersForChapter(
  outline: MasterOutlineResponse,
  characters: CharacterResponse[],
  chapterNumber: number | null,
): WorkbenchCharacter[] {
  const characterNameById = new Map(characters.map((character) => [character.id, character.name]));
  const refs = new Set<string>();
  for (const { beat } of chapterBeats(outline, chapterNumber)) {
    for (const ref of beat.character_refs) {
      const key = characterRefKey(ref);
      if (key) {
        refs.add(key);
      }
    }
  }

  if (refs.size === 0) {
    return [];
  }

  return characters
    .filter((character) => refs.has(character.id) || refs.has(character.name))
    .map((character) => ({
      id: character.id,
      name: character.name,
      role: character.role,
      status: character.status,
      relationships: characterRelationshipsForWorkbench(character.relationships, characterNameById),
    }));
}

function buildOutlineTargetOptions(outline: MasterOutlineResponse): OutlineTargetOption[] {
  const options: OutlineTargetOption[] = [
    {
      value: "总纲标题",
      label: `总纲标题 · ${outline.title}`,
    },
  ];

  outline.arcs.forEach((arc, arcPosition) => {
    const arcNumber = arc.index || arcPosition + 1;
    const arcPath = `Arc ${arcNumber}`;
    options.push(
      { value: arcPath, label: `${arc.title} · 标题` },
      { value: `${arcPath} / summary`, label: `${arc.title} · 摘要` },
      { value: `${arcPath} / chapter_range_start`, label: `${arc.title} · 起始章节` },
      { value: `${arcPath} / chapter_range_end`, label: `${arc.title} · 结束章节` },
      { value: `${arcPath} / status`, label: `${arc.title} · 状态` },
    );

    arc.beats.forEach((beat, beatIndex) => {
      const beatPath = `${arcPath} / Beat ${beatIndex + 1}`;
      const beatLabel = `${arc.title} / Beat ${beatIndex + 1}`;
      options.push(
        { value: beatPath, label: `${beatLabel} · ${beat.summary}` },
        { value: `${beatPath} / summary`, label: `${beatLabel} · 摘要` },
        { value: `${beatPath} / type`, label: `${beatLabel} · 类型` },
        { value: `${beatPath} / chapter_slot`, label: `${beatLabel} · 章节位` },
        { value: `${beatPath} / constraints`, label: `${beatLabel} · 约束` },
        { value: `${beatPath} / foreshadowing`, label: `${beatLabel} · 伏笔` },
        { value: `${beatPath} / character_refs`, label: `${beatLabel} · 人物引用` },
        { value: `${beatPath} / plotlines`, label: `${beatLabel} · 主线绑定` },
      );
    });
  });

  return options;
}

export function Editor() {
  const { language, t } = useI18n();
  const currentChapterKey = useEditorStore((state) => state.currentChapterKey);
  const currentSceneId = useEditorStore((state) => state.currentSceneId);
  const currentSceneTitleKey = useEditorStore((state) => state.currentSceneTitleKey);
  const draft = useEditorStore((state) => state.draft);
  const saveState = useEditorStore((state) => state.saveState);
  const setDraft = useEditorStore((state) => state.setDraft);
  const setCurrentScene = useEditorStore((state) => state.setCurrentScene);
  const markSaved = useEditorStore((state) => state.markSaved);
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const currentNovelName = useSessionStore((state) => state.currentNovelName);
  const currentTaskId = useSessionStore((state) => state.currentTaskId);
  const sendV2Frame = useSessionStore((state) => state.sendV2Frame);
  const liveGenerationJobId = useSessionStore((state) => state.liveGenerationJobId);
  const liveGenerationOperation = useSessionStore((state) => state.liveGenerationOperation);
  const liveGeneratedText = useSessionStore((state) => state.liveGeneratedText);
  const liveGenerationStatus = useSessionStore((state) => state.liveGenerationStatus);
  const liveGenerationError = useSessionStore((state) => state.liveGenerationError);
  const liveGenerationInterruption = useSessionStore(
    (state) => state.liveGenerationInterruption,
  );
  const streamAnnotations = useSessionStore((state) => state.streamAnnotations);
  const revisionHunks = useSessionStore((state) => state.revisionHunks);
  const agentStatuses = useSessionStore((state) => state.agentStatuses);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const openCharacterChangeDetail = useSessionStore((state) => state.openCharacterChangeDetail);
  const setCurrentTaskId = useSessionStore((state) => state.setCurrentTaskId);
  const setJobCounts = useSessionStore((state) => state.setJobCounts);
  const setCurrentJobStep = useSessionStore((state) => state.setCurrentJobStep);
  const recordRevisionHunk = useSessionStore((state) => state.recordRevisionHunk);
  const resetLiveGeneration = useSessionStore((state) => state.resetLiveGeneration);
  const setRiskState = useSessionStore((state) => state.setRiskState);
  const interventionNotificationVersion = useSessionStore(
    (state) => state.interventionNotificationVersion,
  );
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [submitRecoveryHint, setSubmitRecoveryHint] = useState<string | null>(null);
  const [draftConflict, setDraftConflict] = useState<LocalizedMessage | null>(null);
  const [draftRecoveryMessage, setDraftRecoveryMessage] = useState<string | null>(null);
  const [jobRecoveryMessage, setJobRecoveryMessage] = useState<string | null>(null);
  const [nextChapterPlan, setNextChapterPlan] = useState<string[]>([]);
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  const [pendingIntervention, setPendingIntervention] = useState<
    ProduceNextChapterResponse["pending_intervention"]
  >(null);
  const [pendingInterventionCount, setPendingInterventionCount] = useState(0);
  const [interventionModifyDraft, setInterventionModifyDraft] = useState("");
  const [isInterventionModifyOpen, setIsInterventionModifyOpen] = useState(false);
  const [planningModifyDraft, setPlanningModifyDraft] = useState("");
  const [planningChapterRangeDraft, setPlanningChapterRangeDraft] = useState("");
  const [planningPacingTargetDraft, setPlanningPacingTargetDraft] = useState("");
  const [planningPlotlineInstructionDraft, setPlanningPlotlineInstructionDraft] = useState("");
  const [isPlanningModifyOpen, setIsPlanningModifyOpen] = useState(false);
  const [chapterRevisionDraft, setChapterRevisionDraft] = useState("");
  const [isChapterRevisionOpen, setIsChapterRevisionOpen] = useState(false);
  const [outlineUpdateDraft, setOutlineUpdateDraft] = useState("");
  const [outlineUpdateTargetDraft, setOutlineUpdateTargetDraft] = useState("");
  const [outlineUpdateStrategyDraft, setOutlineUpdateStrategyDraft] = useState("");
  const [outlineUpdateDependencyDraft, setOutlineUpdateDependencyDraft] = useState("");
  const [outlineUpdateTargetOptions, setOutlineUpdateTargetOptions] = useState<OutlineTargetOption[]>([]);
  const [isOutlineUpdateOpen, setIsOutlineUpdateOpen] = useState(false);
  const [falsePositiveDraft, setFalsePositiveDraft] = useState("");
  const [isFalsePositiveOpen, setIsFalsePositiveOpen] = useState(false);
  const [outlineRollbackSnapshotId, setOutlineRollbackSnapshotId] = useState("");
  const [isOutlineRollbackOpen, setIsOutlineRollbackOpen] = useState(false);
  const [branchSwitchBranchId, setBranchSwitchBranchId] = useState("");
  const [isBranchSwitchOpen, setIsBranchSwitchOpen] = useState(false);
  const [includeCharacterTraits, setIncludeCharacterTraits] = useState(true);
  const [includeCharacterRelationships, setIncludeCharacterRelationships] = useState(true);
  const [selectedCharacterTraits, setSelectedCharacterTraits] = useState<string[]>([]);
  const [selectedCharacterRelationshipTargets, setSelectedCharacterRelationshipTargets] = useState<string[]>([]);
  const [characterConflictResolutions, setCharacterConflictResolutions] = useState<
    Record<string, CharacterConflictResolution>
  >({});
  const [characterFieldConflictResolutions, setCharacterFieldConflictResolutions] = useState<
    Record<string, CharacterConflictResolution>
  >({});
  const [isCharacterChangeDetailOpen, setIsCharacterChangeDetailOpen] = useState(false);
  const [draftRevision, setDraftRevision] = useState<number | null>(null);
  const [currentChapterId, setCurrentChapterId] = useState<string | null>(null);
  const [chapterPreviewText, setChapterPreviewText] = useState<string | null>(null);
  const [chapterAnnotations, setChapterAnnotations] = useState<ManuscriptAnnotation[]>([]);
  const [defaultWordCountTarget, setDefaultWordCountTarget] = useState(loadDefaultWordCountTarget);
  const [chapterWordCountOverride, setChapterWordCountOverride] =
    useState<WordCountTarget | null>(null);
  const [wordCountTargetDraft, setWordCountTargetDraft] = useState(defaultWordCountTarget);
  const [isWordCountSettingsOpen, setIsWordCountSettingsOpen] = useState(false);
  const [guidedInterviewStep, setGuidedInterviewStep] = useState<GuidedInterviewStep | null>(null);
  const [guidedInterviewDraft, setGuidedInterviewDraft] = useState<GuidedInterviewDraft>({});
  const [guidedCrossValidationQuickReplies, setGuidedCrossValidationQuickReplies] =
    useState<AgentQuickReply[] | null>(null);
  const [guidedCrossValidationFinding, setGuidedCrossValidationFinding] =
    useState<CrossEntityFinding | null>(null);
  const [guidedSetupWorldBible, setGuidedSetupWorldBible] = useState<WorldBibleResponse | null>(
    null,
  );
  const [workbenchOutlineNodes, setWorkbenchOutlineNodes] = useState<WorkbenchOutlineNode[]>([]);
  const [workbenchHooks, setWorkbenchHooks] = useState<WorkbenchHook[]>([]);
  const [workbenchCharacters, setWorkbenchCharacters] = useState<WorkbenchCharacter[]>([]);
  const [relatedWorldRules, setRelatedWorldRules] = useState<RelatedWorldRule[]>([]);
  const [isSubmitting, setIsSubmitting] = useState(false);
  const [isGeneratingPreview, setIsGeneratingPreview] = useState(false);
  const [liveGenerationStartedAtByJob, setLiveGenerationStartedAtByJob] = useState<
    Record<string, number>
  >({});
  const [agentMessages, setAgentMessages] = useState([
    {
      id: "director-initial",
      role: "Director",
      text: "我会根据本章草稿与实时预览协调写作、审查和返修。",
      timestamp: "09:00",
    },
  ]);
  const currentChapter = t(currentChapterKey);
  const currentScene = t(currentSceneTitleKey);
  const visibleAnnotations = mergeManuscriptAnnotations(chapterAnnotations, streamAnnotations);
  const chapterWordCountTarget = chapterWordCountOverride ?? defaultWordCountTarget;
  const currentRevisionHunks = currentChapterId
    ? revisionHunks.filter((hunk) => hunk.chapterId === currentChapterId)
    : [];
  const revisionDiffHunks: RevisionDiffHunk[] =
    currentRevisionHunks.length > 0
      ? currentRevisionHunks.map((hunk) => ({
          id: hunk.hunkId,
          before: hunk.before,
          after: hunk.after,
        }))
      : currentChapterId
        ? [
            {
              id: "default-revision-hunk",
              before: "自己还有退路",
              after: "自己已经没有退路",
            },
          ]
        : [];
  const pendingCharacterChangeDetail =
    pendingIntervention?.point === "character_change"
      ? characterChangeDetailFromDescription(pendingIntervention.description)
      : {
          name: "",
          rawJson: "",
          conflicts: [],
          fieldConflicts: [],
          hasTraits: false,
          hasRelationships: false,
          traits: [],
          relationships: [],
        };
  const pendingInterventionConflicts = pendingCharacterChangeDetail.conflicts;
  const pendingInterventionConflictGroups = groupCharacterConflicts(pendingInterventionConflicts);
  const directorQuickReplies =
    guidedInterviewStep === "premise"
      ? GUIDE_PREMISE_QUICK_REPLIES
      : guidedInterviewStep === "characters"
        ? GUIDE_CHARACTER_QUICK_REPLIES
        : guidedInterviewStep === "world"
          ? GUIDE_WORLD_QUICK_REPLIES
          : guidedInterviewStep === "arcs"
          ? GUIDE_ARC_QUICK_REPLIES
          : guidedCrossValidationQuickReplies ?? DIRECTOR_QUICK_REPLIES;

  useEffect(() => {
    let active = true;

    async function loadNovelWordCountTarget() {
      if (!currentNovelId) {
        return;
      }

      try {
        const settings = await getNovelSettings(currentNovelId);
        if (!active) {
          return;
        }
        const target = {
          min: settings.default_length_target_min,
          max: settings.default_length_target_max,
        };
        if (isValidWordCountTarget(target)) {
          setDefaultWordCountTarget(target);
          saveDefaultWordCountTarget(target);
        }
      } catch {
        // Keep the locally cached target when backend settings are unavailable.
      }
    }

    void loadNovelWordCountTarget();

    return () => {
      active = false;
    };
  }, [currentNovelId]);

  useEffect(() => {
    if (pendingIntervention?.point !== "character_change") {
      setSelectedCharacterTraits([]);
      setSelectedCharacterRelationshipTargets([]);
      setCharacterConflictResolutions({});
      setCharacterFieldConflictResolutions({});
      setIsCharacterChangeDetailOpen(false);
      return;
    }

    setSelectedCharacterTraits(pendingCharacterChangeDetail.traits);
    setSelectedCharacterRelationshipTargets(
      pendingCharacterChangeDetail.relationships.map((relationship) => relationship.target),
    );
    setCharacterConflictResolutions({});
    setCharacterFieldConflictResolutions({});
    setIsCharacterChangeDetailOpen(false);
  }, [pendingIntervention?.id, pendingIntervention?.point]);

  useEffect(() => {
    if (!liveGenerationJobId) {
      return;
    }

    if (liveGenerationStatus === "streaming") {
      setLiveGenerationStartedAtByJob((current) =>
        current[liveGenerationJobId] === undefined
          ? { ...current, [liveGenerationJobId]: Date.now() }
          : current,
      );
      return;
    }

    if (liveGenerationStatus !== "completed") {
      return;
    }

    const completedAt = Date.now();
    const wordCount = countManuscriptWords(liveGeneratedText);
    const elapsed = formatElapsedTime(
      liveGenerationStartedAtByJob[liveGenerationJobId],
      completedAt,
    );
    const isPolishCompletion = liveGenerationOperation === "polish";

    setAgentMessages((messages) => {
      const messageId = isPolishCompletion
        ? `polisher-summary-${liveGenerationJobId}`
        : `writer-summary-${liveGenerationJobId}`;
      if (messages.some((message) => message.id === messageId)) {
        return messages;
      }

      return [
        ...messages,
        {
          id: messageId,
          role: isPolishCompletion ? "Polisher" : "Writer",
          text: isPolishCompletion
            ? `润色完成。\n字数：${wordCount}\n耗时：${elapsed}`
            : `写作完成。\n字数：${wordCount}\n耗时：${elapsed}`,
          timestamp: new Intl.DateTimeFormat(language === "zh" ? "zh-CN" : "en-US", {
            hour: "2-digit",
            minute: "2-digit",
            hour12: false,
          }).format(new Date(completedAt)),
        },
      ];
    });
  }, [
    language,
    liveGeneratedText,
    liveGenerationJobId,
    liveGenerationOperation,
    liveGenerationStartedAtByJob,
    liveGenerationStatus,
  ]);

  useEffect(() => {
    let active = true;

    async function loadGuidedSetupDraft() {
      if (!currentNovelId) {
        return;
      }

      try {
        const response = await getGuidedSetupDraft(currentNovelId);
        if (!active || !response.current_step) {
          return;
        }
        if (
          response.current_step !== "premise" &&
          response.current_step !== "characters" &&
          response.current_step !== "world" &&
          response.current_step !== "arcs"
        ) {
          return;
        }

        setGuidedInterviewDraft(guidedInterviewDraftFromRecord(response.draft));
        setGuidedInterviewStep(response.current_step);
        const timestamp = new Intl.DateTimeFormat(language === "zh" ? "zh-CN" : "en-US", {
          hour: "2-digit",
          minute: "2-digit",
          hour12: false,
        }).format(new Date());
        appendGuidedInterviewPrompt(response.current_step, timestamp);
      } catch {
        // Draft recovery is best-effort; normal editor loading should continue.
      }
    }

    void loadGuidedSetupDraft();

    return () => {
      active = false;
    };
  }, [currentNovelId, language]);

  useEffect(() => {
    let active = true;

    async function loadOutlineTargets() {
      if (!currentNovelId || !isOutlineUpdateOpen) {
        setOutlineUpdateTargetOptions([]);
        return;
      }

      try {
        const outline = await getMasterOutline(currentNovelId);
        if (active) {
          setOutlineUpdateTargetOptions(buildOutlineTargetOptions(outline));
        }
      } catch {
        if (active) {
          setOutlineUpdateTargetOptions([]);
        }
      }
    }

    void loadOutlineTargets();

    return () => {
      active = false;
    };
  }, [currentNovelId, isOutlineUpdateOpen]);

  useEffect(() => {
    if (streamAnnotations.length === 0) {
      return;
    }

    setAgentMessages((messages) => {
      const existingIds = new Set(messages.map((message) => message.id));
      const annotationMessages = streamAnnotations
        .filter((annotation) => !existingIds.has(`annotation-report-${annotation.id}`))
        .map((annotation) => ({
          id: `annotation-report-${annotation.id}`,
          role: annotation.agent,
          text: annotation.suggestion
            ? `${annotation.message}\n建议：${annotation.suggestion}`
            : annotation.message,
          timestamp: new Intl.DateTimeFormat(language === "zh" ? "zh-CN" : "en-US", {
            hour: "2-digit",
            minute: "2-digit",
            hour12: false,
          }).format(new Date()),
        }));

      return annotationMessages.length > 0 ? [...messages, ...annotationMessages] : messages;
    });
  }, [language, streamAnnotations]);

  useEffect(() => {
    let active = true;

    async function loadDraft() {
      if (!currentNovelId) {
        return;
      }

      try {
        const loaded = await getSceneDraft(currentNovelId, currentSceneId);

        if (active) {
          setDraftRevision(loaded?.revision ?? null);

          if (useEditorStore.getState().saveState !== "dirty") {
            setDraft(loaded?.draft_text ?? "");
            markSaved();
          }
        }
      } catch {
        if (active) {
          setDraftRevision(null);
        }
      }
    }

    void loadDraft();

    return () => {
      active = false;
    };
  }, [currentNovelId, currentSceneId, markSaved, setDraft]);

  useEffect(() => {
    let active = true;

    async function loadWorkbenchSnapshot() {
      if (!currentNovelId) {
        return;
      }

      try {
        const snapshot = await getWorkbenchSnapshot(currentNovelId);
        if (!active) {
          return;
        }

        setAgentMessages(
          snapshot.messages.length > 0
            ? snapshot.messages.map((message) => ({
                id: message.id,
                role: message.role,
                text: message.content,
                timestamp: new Intl.DateTimeFormat(language === "zh" ? "zh-CN" : "en-US", {
                  hour: "2-digit",
                  minute: "2-digit",
                  hour12: false,
                }).format(new Date(message.created_at)),
              }))
            : [
                {
                  id: "director-initial",
                  role: "Director",
                  text: "我会根据本章草稿与实时预览协调写作、审查和返修。",
                  timestamp: "09:00",
                },
              ],
        );

        const chapter = snapshot.chapters[0] ?? null;
        if (chapter) {
          setCurrentChapterId(chapter.id);
          setChapterPreviewText(chapter.content);
          setWorkbenchOutlineNodes(
            snapshot.chapters.map((item) => ({
              id: item.id,
              title: item.title,
              status: item.status,
            })),
          );
        }
        setWorkbenchCharacters(workbenchCharactersFromSnapshot(snapshot.context.characters));
        setWorkbenchHooks(workbenchHooksFromSnapshot(snapshot.context.plotlines));
        setRelatedWorldRules(worldRulesFromSnapshot(snapshot.context.world_rules));

        setCurrentTaskId(snapshot.job?.id ?? null);
        setCurrentJobStep(snapshot.job ? `${snapshot.job.kind}:${snapshot.job.status}` : null);

        setPendingIntervention(
          snapshot.intervention?.status === "pending"
            ? {
                id: snapshot.intervention.id,
                point: snapshot.intervention.point,
                label: snapshot.intervention.label,
                description: snapshot.intervention.description,
                actions: snapshot.intervention.actions,
              }
            : null,
        );

        if (chapter && snapshot.revision) {
          snapshot.revision.hunks.forEach((hunk) => {
            recordRevisionHunk({
              chapterId: chapter.id,
              hunkId: hunk.id,
              before: hunk.before,
              after: hunk.after,
              status: hunk.status,
              action:
                hunk.status === "accepted"
                  ? "accept"
                  : hunk.status === "reverted"
                    ? "revert"
                    : null,
            });
          });
        }
      } catch {
        // The existing local workbench remains usable while the snapshot is unavailable.
      }
    }

    void loadWorkbenchSnapshot();
    return () => {
      active = false;
    };
  }, [
    currentNovelId,
    language,
    recordRevisionHunk,
    setCurrentJobStep,
    setCurrentTaskId,
  ]);

  useEffect(() => {
    let active = true;

    async function loadChapterPreview() {
      if (!currentNovelId) {
        setCurrentChapterId(null);
        setChapterPreviewText(null);
        setChapterAnnotations([]);
        setChapterWordCountOverride(null);
        setWorkbenchOutlineNodes([]);
        setWorkbenchHooks([]);
        setWorkbenchCharacters([]);
        setRelatedWorldRules([]);
        return;
      }

      try {
        const response = await listChapters(currentNovelId);
        const chapter = response.chapters[0] ?? null;
        const chapterNumber = chapter?.chapter_number ?? null;
        const nextAnnotations =
          chapter?.annotations
            .filter((annotation) => !annotation.resolved)
            .map(manuscriptAnnotationFromChapter) ?? [];

        if (active) {
          setCurrentChapterId(chapter?.chapter_id ?? null);
          setChapterPreviewText(chapter?.content || chapter?.draft || null);
          setChapterAnnotations(nextAnnotations);
          setChapterWordCountOverride(
            chapter &&
              (chapter.length_target_min !== null || chapter.length_target_max !== null)
              ? {
                  min: chapter.length_target_min ?? defaultWordCountTarget.min,
                  max: chapter.length_target_max ?? defaultWordCountTarget.max,
                }
                : null,
          );
          setAgentMessages((messages) => {
            const existingIds = new Set(messages.map((message) => message.id));
            const annotationMessages = nextAnnotations
              .filter((annotation) => !existingIds.has(`annotation-report-${annotation.id}`))
              .map((annotation) => ({
                id: `annotation-report-${annotation.id}`,
                role: annotation.agent,
                text: annotation.suggestion
                  ? `${annotation.message}\n建议：${annotation.suggestion}`
                  : annotation.message,
                timestamp: new Intl.DateTimeFormat(language === "zh" ? "zh-CN" : "en-US", {
                  hour: "2-digit",
                  minute: "2-digit",
                  hour12: false,
                }).format(new Date()),
              }));

            return annotationMessages.length > 0
              ? [...messages, ...annotationMessages]
              : messages;
          });
        }

        try {
          const [outline, worldBible, charactersResponse] = await Promise.all([
            getMasterOutline(currentNovelId),
            getWorldBible(currentNovelId),
            listCharacters(currentNovelId),
          ]);

          if (active) {
            setWorkbenchOutlineNodes(outlineNodesForChapter(outline, chapterNumber));
            setWorkbenchHooks(hooksForChapter(outline, chapterNumber));
            setWorkbenchCharacters(
              charactersForChapter(outline, charactersResponse.characters, chapterNumber),
            );
            setRelatedWorldRules(relatedWorldRulesForChapter(outline, worldBible, chapterNumber));
          }
        } catch {
          if (active) {
            setWorkbenchOutlineNodes([]);
            setWorkbenchHooks([]);
            setWorkbenchCharacters([]);
            setRelatedWorldRules([]);
          }
        }
      } catch {
        if (active) {
          setCurrentChapterId(null);
          setChapterPreviewText(null);
          setChapterAnnotations([]);
          setChapterWordCountOverride(null);
          setWorkbenchOutlineNodes([]);
          setWorkbenchHooks([]);
          setWorkbenchCharacters([]);
          setRelatedWorldRules([]);
        }
      }
    }

    void loadChapterPreview();

    return () => {
      active = false;
    };
  }, [currentNovelId, defaultWordCountTarget, language]);

  useEffect(() => {
    let active = true;

    async function loadPendingInterventions() {
      if (!currentNovelId) {
        setPendingInterventionCount(0);
        return;
      }

      try {
        const response = await listInterventions(currentNovelId, "pending");
        if (active) {
          setPendingInterventionCount(response.interventions.length);
        }
      } catch {
        if (active) {
          setPendingInterventionCount(0);
        }
      }
    }

    void loadPendingInterventions();

    return () => {
      active = false;
    };
  }, [currentNovelId, interventionNotificationVersion]);

  useEffect(() => {
    setIncludeCharacterTraits(true);
    setIncludeCharacterRelationships(true);
    setIsChapterRevisionOpen(false);
    setChapterRevisionDraft("");
    setIsPlanningModifyOpen(false);
    setPlanningModifyDraft("");
    setIsOutlineUpdateOpen(false);
    setOutlineUpdateDraft("");
    setIsFalsePositiveOpen(false);
    setFalsePositiveDraft("");
    setIsOutlineRollbackOpen(false);
    setOutlineRollbackSnapshotId("");
    setIsBranchSwitchOpen(false);
    setBranchSwitchBranchId("");
  }, [pendingIntervention?.id]);

  useEffect(() => {
    if (!currentNovelId || saveState !== "dirty") {
      return undefined;
    }

    const timeout = window.setTimeout(() => {
      void (async () => {
        try {
          const saved = await saveSceneDraft(currentNovelId, currentSceneId, {
            base_revision: draftRevision,
            draft_text: draft,
          });

          setDraftConflict(null);
          setDraftRevision(saved.revision);
          markSaved();
        } catch (error) {
          setDraftConflict(
            error instanceof Error && error.message.includes("409")
              ? { key: "editor.draftChangedElsewhere" }
              : { key: "editor.autosaveUnavailable" },
          );
        }
      })();
    }, 800);

    return () => window.clearTimeout(timeout);
  }, [currentNovelId, currentSceneId, draft, draftRevision, markSaved, saveState]);

  async function handleSubmit() {
    if (!currentNovelId) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }
    if (!currentChapterId) {
      setSubmitError(t("editor.chapterUnavailable"));
      return;
    }

    setSubmitError(null);
    setSubmitRecoveryHint(null);
    setIsSubmitting(true);

    try {
      const idempotencyKey = globalThis.crypto?.randomUUID?.() ?? `${currentSceneId}-${Date.now()}`;
      const result = await startV2ChapterWrite(currentNovelId, currentChapterId, {
        idempotency_key: idempotencyKey,
        novel_id: currentNovelId,
        scene_drafts: [
          {
            scene_id: currentSceneId,
            text: draft,
          },
        ],
      });
      setJobCounts(result.accepted_scene_count, result.blocked_scene_count);
      setCurrentJobStep("write_chapter_accepted");
      setRiskState(0, null);
      setCurrentTaskId(result.job_id);
    } catch (error) {
      const message = error instanceof Error ? error.message : "";
      setSubmitError(
        message
          ? t("editor.startJobUnavailableWithMessage", { message })
          : t("editor.startJobUnavailable"),
      );
      setSubmitRecoveryHint(t(recoveryHintKeyForSubmitError(message)));
    } finally {
      setIsSubmitting(false);
    }
  }

  async function handleGeneratePreview() {
    if (!currentNovelId) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }

    setSubmitError(null);
    setSubmitRecoveryHint(null);
    setIsGeneratingPreview(true);

    try {
      const result = await startGeneratePreview({
        prompt: draft.trim() || `${currentChapter} ${currentScene}`,
        operation: "draft_chapter",
        novel_id: currentNovelId,
      });
      resetLiveGeneration(result.job_id);
      setCurrentTaskId(result.job_id);
      setCurrentJobStep("provider_generation_started");
    } catch (error) {
      const message = error instanceof Error ? error.message : "";
      setSubmitError(
        message
          ? t("editor.startJobUnavailableWithMessage", { message })
          : t("editor.startJobUnavailable"),
      );
      setSubmitRecoveryHint(t(recoveryHintKeyForSubmitError(message)));
    } finally {
      setIsGeneratingPreview(false);
    }
  }

  async function handleReloadScene() {
    if (!currentNovelId) {
      return;
    }

    const loaded = await getSceneDraft(currentNovelId, currentSceneId);
    setDraft(loaded?.draft_text ?? "");
    setDraftRevision(loaded?.revision ?? null);
    setDraftConflict(null);
    setDraftRecoveryMessage(null);
    markSaved();
  }

  async function handleKeepLocalCopy() {
    const recovery = await recoverDraftConflict();
    setDraftRecoveryMessage(recovery.message);
  }

  async function handleCancelJob() {
    if (!currentTaskId) {
      setJobRecoveryMessage(t("editor.noActiveJobCancel"));
      return;
    }

    try {
      const job = await cancelJob(currentTaskId);
      setCurrentJobStep(job.progress_step);
      setJobRecoveryMessage(t("editor.jobStatus", { status: formatStatus(language, job.status) }));
    } catch (error) {
      setJobRecoveryMessage(
        error instanceof Error
          ? t("editor.cancelFailedWithMessage", { message: error.message })
          : t("editor.cancelFailed"),
      );
    }
  }

  async function handleRetryJob() {
    if (!currentTaskId) {
      setJobRecoveryMessage(t("editor.noActiveJobRetry"));
      return;
    }

    try {
      const job = await retryJob(currentTaskId);
      setCurrentTaskId(job.queue_job_id);
      setCurrentJobStep(job.progress_step);
      setJobRecoveryMessage(t("editor.jobStatus", { status: formatStatus(language, job.status) }));
    } catch (error) {
      setJobRecoveryMessage(
        error instanceof Error
          ? t("editor.retryFailedWithMessage", { message: error.message })
          : t("editor.retryFailed"),
      );
    }
  }

  async function handleProduceNextChapterPlan() {
    if (!currentNovelId) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }

    try {
      const plan = await produceNextChapterPlan(currentNovelId, {
        human_intervention_required: false,
      });
      const planStages = formatPlanStages(plan.stages);
      setNextChapterPlan(plan.stages);
      setPendingIntervention(plan.pending_intervention ?? null);
      setIsInterventionModifyOpen(false);
      setInterventionModifyDraft("");
      setAgentMessages((messages) => {
        const message = {
          id: "outliner-summary",
          role: "Outliner",
          text: `场景大纲已生成。\n场景数：${plan.stages.length}\n大纲要点：${planStages}`,
          timestamp: new Intl.DateTimeFormat(language === "zh" ? "zh-CN" : "en-US", {
            hour: "2-digit",
            minute: "2-digit",
            hour12: false,
          }).format(new Date()),
        };
        return messages.some((existing) => existing.id === message.id)
          ? messages.map((existing) => (existing.id === message.id ? message : existing))
          : [...messages, message];
      });
      setActionMessage(
        plan.pending_intervention
          ? null
          : `下一章流程：${planStages}`,
      );
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : t("editor.startJobUnavailable"));
    }
  }

  async function handleResolveIntervention(decision: string, decisionNote?: string) {
    if (!currentNovelId || !pendingIntervention?.id) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }

    try {
      const result = await resolveIntervention(currentNovelId, pendingIntervention.id, {
        decision,
        decision_note: decisionNote,
      });
      setPendingIntervention(null);
      setIsInterventionModifyOpen(false);
      setInterventionModifyDraft("");
      setIsPlanningModifyOpen(false);
      setPlanningModifyDraft("");
      setIsChapterRevisionOpen(false);
      setChapterRevisionDraft("");
      setIsOutlineUpdateOpen(false);
      setOutlineUpdateDraft("");
      setIsFalsePositiveOpen(false);
      setFalsePositiveDraft("");
      setIsOutlineRollbackOpen(false);
      setOutlineRollbackSnapshotId("");
      setIsBranchSwitchOpen(false);
      setBranchSwitchBranchId("");
      setPendingInterventionCount((count) => Math.max(0, count - 1));
      setActionMessage(`审批已处理：${result.decision}`);
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : t("editor.startJobUnavailable"));
    }
  }

  function handleInterventionAction(action: string) {
    if (action === "modify") {
      if (isPlanningIntervention(pendingIntervention?.point)) {
        setIsPlanningModifyOpen(true);
        setIsInterventionModifyOpen(false);
        setIsChapterRevisionOpen(false);
        setIsOutlineUpdateOpen(false);
        setIsFalsePositiveOpen(false);
        setIsOutlineRollbackOpen(false);
        setIsBranchSwitchOpen(false);
        return;
      }
      setIsInterventionModifyOpen(true);
      setIsPlanningModifyOpen(false);
      setIsChapterRevisionOpen(false);
      setIsOutlineUpdateOpen(false);
      setIsFalsePositiveOpen(false);
      setIsOutlineRollbackOpen(false);
      setIsBranchSwitchOpen(false);
      return;
    }

    if (action === "revise_chapter" && pendingIntervention?.point === "deviation_review") {
      setIsChapterRevisionOpen(true);
      setIsInterventionModifyOpen(false);
      setIsPlanningModifyOpen(false);
      setIsOutlineUpdateOpen(false);
      setIsFalsePositiveOpen(false);
      setIsOutlineRollbackOpen(false);
      setIsBranchSwitchOpen(false);
      return;
    }

    if (action === "update_outline" && pendingIntervention?.point === "deviation_review") {
      setIsOutlineUpdateOpen(true);
      setIsChapterRevisionOpen(false);
      setIsInterventionModifyOpen(false);
      setIsPlanningModifyOpen(false);
      setIsFalsePositiveOpen(false);
      setIsOutlineRollbackOpen(false);
      setIsBranchSwitchOpen(false);
      return;
    }

    if (
      action === "override_false_positive" &&
      pendingIntervention?.point === "revision_arbitration"
    ) {
      setIsFalsePositiveOpen(true);
      setIsChapterRevisionOpen(false);
      setIsOutlineUpdateOpen(false);
      setIsInterventionModifyOpen(false);
      setIsPlanningModifyOpen(false);
      setIsOutlineRollbackOpen(false);
      setIsBranchSwitchOpen(false);
      return;
    }

    if (action === "restore_snapshot" && pendingIntervention?.point === "outline_rollback") {
      setIsOutlineRollbackOpen(true);
      setIsChapterRevisionOpen(false);
      setIsOutlineUpdateOpen(false);
      setIsFalsePositiveOpen(false);
      setIsInterventionModifyOpen(false);
      setIsPlanningModifyOpen(false);
      setIsBranchSwitchOpen(false);
      return;
    }

    if (action === "switch_branch" && pendingIntervention?.point === "branch_switch") {
      setIsBranchSwitchOpen(true);
      setIsChapterRevisionOpen(false);
      setIsOutlineUpdateOpen(false);
      setIsFalsePositiveOpen(false);
      setIsOutlineRollbackOpen(false);
      setIsInterventionModifyOpen(false);
      setIsPlanningModifyOpen(false);
      return;
    }

    if (action === "approve" && pendingIntervention?.point === "character_change") {
      const conflictResolutions = pendingInterventionConflictGroups.flatMap((group) => {
        const resolution = characterConflictResolutions[group.category];
        return resolution ? [{ category: group.category, resolution }] : [];
      });
      const fieldConflictResolutions = pendingCharacterChangeDetail.fieldConflicts.flatMap(
        (conflict) => {
          const resolution = characterFieldConflictResolutions[characterFieldConflictKey(conflict)];
          return resolution
            ? [
                {
                  category: conflict.category,
                  field: conflict.field,
                  resolution,
                  current_value: conflict.currentValue,
                  candidate_value: conflict.candidateValue,
                },
              ]
            : [];
        },
      );
      const decisionNote: {
        include_traits: boolean;
        include_relationships: boolean;
        selected_traits: string[];
        selected_relationship_targets: string[];
        conflict_resolutions?: Array<{
          category: string;
          resolution: CharacterConflictResolution;
        }>;
        field_conflict_resolutions?: Array<{
          category: string;
          field: string;
          resolution: CharacterConflictResolution;
          current_value: string;
          candidate_value: string;
        }>;
      } = {
        include_traits: includeCharacterTraits,
        include_relationships: includeCharacterRelationships,
        selected_traits: selectedCharacterTraits,
        selected_relationship_targets: selectedCharacterRelationshipTargets,
      };
      if (conflictResolutions.length > 0) {
        decisionNote.conflict_resolutions = conflictResolutions;
      }
      if (fieldConflictResolutions.length > 0) {
        decisionNote.field_conflict_resolutions = fieldConflictResolutions;
      }
      void handleResolveIntervention(action, JSON.stringify(decisionNote));
      return;
    }

    void handleResolveIntervention(action);
  }

  function handleSubmitChapterRevision() {
    void handleResolveIntervention(
      "revise_chapter",
      JSON.stringify({
        chapter_revision_instruction: chapterRevisionDraft.trim(),
      }),
    );
  }

  function handleSubmitOutlineUpdate() {
    const decisionNote: Record<string, string> = {};
    const outlineUpdateNote = outlineUpdateDraft.trim();
    const targetNode = outlineUpdateTargetDraft.trim();
    const mergeStrategy = outlineUpdateStrategyDraft.trim();
    const dependencyImpact = outlineUpdateDependencyDraft.trim();
    if (outlineUpdateNote) {
      decisionNote.outline_update_note = outlineUpdateNote;
    }
    if (targetNode) {
      decisionNote.target_node = targetNode;
    }
    if (mergeStrategy) {
      decisionNote.merge_strategy = mergeStrategy;
    }
    if (dependencyImpact) {
      decisionNote.dependency_impact = dependencyImpact;
    }
    void handleResolveIntervention("update_outline", JSON.stringify(decisionNote));
  }

  function handleSubmitFalsePositive() {
    void handleResolveIntervention(
      "override_false_positive",
      JSON.stringify({
        false_positive_reason: falsePositiveDraft.trim(),
      }),
    );
  }

  function handleSubmitOutlineRollback() {
    void handleResolveIntervention(
      "restore_snapshot",
      JSON.stringify({
        snapshot_id: outlineRollbackSnapshotId.trim(),
      }),
    );
  }

  function handleSubmitBranchSwitch() {
    void handleResolveIntervention(
      "switch_branch",
      JSON.stringify({
        branch_id: branchSwitchBranchId.trim(),
      }),
    );
  }

  async function handleSaveWordCountTarget() {
    const target = {
      min: Number(wordCountTargetDraft.min),
      max: Number(wordCountTargetDraft.max),
    };

    if (!isValidWordCountTarget(target)) {
      setSubmitError("默认字数范围必须为正整数，且最大字数不能小于最小字数。");
      return;
    }

    try {
      const saved = currentNovelId
        ? await upsertNovelSettings(currentNovelId, {
            default_length_target_min: target.min,
            default_length_target_max: target.max,
          })
        : null;
      const savedTarget = saved
        ? {
            min: saved.default_length_target_min,
            max: saved.default_length_target_max,
          }
        : target;
      setDefaultWordCountTarget(savedTarget);
      saveDefaultWordCountTarget(savedTarget);
      setSubmitError(null);
      setActionMessage("默认字数范围已更新。");
      setIsWordCountSettingsOpen(false);
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "默认字数范围保存失败。");
    }
  }

  function handleSubmitPlanningModify() {
    const decisionNote: Record<string, string> = {};
    const planningAdjustmentNote = planningModifyDraft.trim();
    const chapterRange = planningChapterRangeDraft.trim();
    const pacingTarget = planningPacingTargetDraft.trim();
    const plotlineInstruction = planningPlotlineInstructionDraft.trim();
    if (planningAdjustmentNote) {
      decisionNote.planning_adjustment_note = planningAdjustmentNote;
    }
    if (chapterRange) {
      decisionNote.chapter_range = chapterRange;
    }
    if (pacingTarget) {
      decisionNote.pacing_target = pacingTarget;
    }
    if (plotlineInstruction) {
      decisionNote.plotline_instruction = plotlineInstruction;
    }
    void handleResolveIntervention("modify", JSON.stringify(decisionNote));
  }

  function toggleSelectedCharacterTrait(trait: string, checked: boolean) {
    setSelectedCharacterTraits((selected) =>
      checked
        ? selected.includes(trait)
          ? selected
          : [...selected, trait]
        : selected.filter((value) => value !== trait),
    );
  }

  function toggleSelectedCharacterRelationship(target: string, checked: boolean) {
    setSelectedCharacterRelationshipTargets((selected) =>
      checked
        ? selected.includes(target)
          ? selected
          : [...selected, target]
        : selected.filter((value) => value !== target),
    );
  }

  function setCharacterConflictResolution(
    category: string,
    resolution: CharacterConflictResolution,
  ) {
    setCharacterConflictResolutions((current) => ({
      ...current,
      [category]: resolution,
    }));
  }

  function setCharacterFieldConflictResolution(
    conflictKey: string,
    resolution: CharacterConflictResolution,
  ) {
    setCharacterFieldConflictResolutions((current) => ({
      ...current,
      [conflictKey]: resolution,
    }));
  }

  function handleSendAgentMessage(payload: SendAgentMessagePayload) {
    const timestamp = new Intl.DateTimeFormat(language === "zh" ? "zh-CN" : "en-US", {
      hour: "2-digit",
      minute: "2-digit",
      hour12: false,
    }).format(new Date());

    setAgentMessages((messages) => [
      ...messages,
      {
        id: `user-${Date.now()}`,
        role: "User",
        text: payload.text,
        timestamp,
        quote: payload.quote ?? undefined,
        command: payload.command ?? undefined,
      },
    ]);

    if (payload.command === "/outline") {
      void handleProduceNextChapterPlan();
    } else if (payload.command === "/guide") {
      if (payload.text.trim().toLowerCase() === "start") {
        startGuidedInterview(timestamp);
      } else {
        void handleCompleteGuidedSetup(payload.text, timestamp);
      }
    } else if (payload.command === "/revise") {
      void handleStartRevisionRepair(payload, timestamp);
    } else if (guidedInterviewStep === "premise") {
      const nextDraft = { ...guidedInterviewDraft, premise: payload.text };
      setGuidedInterviewDraft(nextDraft);
      void saveGuidedInterviewDraft("characters", nextDraft);
      advanceGuidedInterviewToCharacters(timestamp);
    } else if (guidedInterviewStep === "characters") {
      const nextDraft = { ...guidedInterviewDraft, characters: payload.text };
      setGuidedInterviewDraft(nextDraft);
      void saveGuidedInterviewDraft("world", nextDraft);
      advanceGuidedInterviewToWorld(timestamp);
    } else if (guidedInterviewStep === "world") {
      const nextDraft = { ...guidedInterviewDraft, world: payload.text };
      setGuidedInterviewDraft(nextDraft);
      void saveGuidedInterviewDraft("arcs", nextDraft);
      advanceGuidedInterviewToArcs(timestamp);
    } else if (guidedInterviewStep === "arcs") {
      const nextDraft = { ...guidedInterviewDraft, arcDecision: payload.text };
      setGuidedInterviewDraft(nextDraft);
      if (payload.text.includes("确认")) {
        setGuidedInterviewStep(null);
        void handleCompleteGuidedSetupRequest(
          guidedSetupRequestFromInterview(nextDraft),
          timestamp,
        );
      } else {
        void saveGuidedInterviewDraft("arcs", nextDraft);
      }
    } else if (
      guidedCrossValidationQuickReplies &&
      payload.text.includes("创建一个护法者人物")
    ) {
      void handleCreateGuardianForGuidedValidation(timestamp);
    } else if (
      guidedCrossValidationQuickReplies &&
      payload.text.includes("修改传承规则")
    ) {
      void handleRelaxInheritanceRuleForGuidedValidation(timestamp);
    } else if (guidedCrossValidationQuickReplies && payload.text.includes("后续再处理")) {
      void deferGuidedCrossValidationFinding(timestamp);
    }
  }

  function startGuidedInterview(timestamp: string) {
    setGuidedInterviewDraft({});
    setGuidedCrossValidationQuickReplies(null);
    setGuidedCrossValidationFinding(null);
    setGuidedInterviewStep("premise");
    appendGuidedInterviewPrompt("premise", timestamp);
  }

  function advanceGuidedInterviewToCharacters(timestamp: string) {
    setGuidedInterviewStep("characters");
    appendGuidedInterviewPrompt("characters", timestamp);
  }

  function advanceGuidedInterviewToWorld(timestamp: string) {
    setGuidedInterviewStep("world");
    appendGuidedInterviewPrompt("world", timestamp);
  }

  function advanceGuidedInterviewToArcs(timestamp: string) {
    setGuidedInterviewStep("arcs");
    appendGuidedInterviewPrompt("arcs", timestamp);
  }

  function appendGuidedInterviewPrompt(step: GuidedInterviewStep, timestamp: string) {
    const promptByStep: Record<GuidedInterviewStep, string> = {
      premise:
        "主题一：前提与结局\n欢迎！让我们先建立故事的核心骨架。这个故事讲的是什么？用一句话描述。也可以先选一个快捷预设，再补充你自己的细节。",
      characters:
        "主题二：主要人物\n现在聊聊人物。主角的性格、弱点和欲望是什么？反派是谁，或者最大的对抗力量来自哪里？还需要导师、伙伴或恋人吗？",
      world:
        "主题三：世界观设定\n你的故事里，力量体系是怎样的？这个世界的地理和政治格局是什么？请先选一个类型预设，或直接描述核心世界规则。",
      arcs:
        '主题四：弧结构确认\n我先按你的回答整理三段弧结构：\nArc 1 "深渊觉醒"：废柴现世到传承觉醒\nArc 2 "逆命而行"：传承代价显现到身份暴露\nArc 3 "九霄之巅"：复仇之路到站在巅峰\n这是你的意思吗？需要调整什么？',
    };
    const id = `guided-interview-${step}`;
    setAgentMessages((messages) => {
      if (messages.some((message) => message.id === id)) {
        return messages;
      }

      return [
        ...messages,
        {
          id,
          role: "Director",
          text: promptByStep[step],
          timestamp,
        },
      ];
    });
  }

  async function saveGuidedInterviewDraft(
    currentStep: GuidedInterviewStep,
    draft: GuidedInterviewDraft,
  ) {
    if (!currentNovelId) {
      return;
    }

    try {
      await upsertGuidedSetupDraft(currentNovelId, {
        current_step: currentStep,
        draft: {
          ...draft,
        },
      });
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "总纲引导草稿保存失败。");
    }
  }

  async function handleCompleteGuidedSetup(prompt: string, timestamp: string) {
    await handleCompleteGuidedSetupRequest(guidedSetupRequestForPrompt(prompt), timestamp);
  }

  async function handleCompleteGuidedSetupRequest(
    request: GuidedSetupRequest,
    timestamp: string,
  ) {
    if (!currentNovelId) {
      setSubmitError("请先创建或选择小说，再启动总纲引导。");
      return;
    }

    try {
      setSubmitError(null);
      const response = await completeGuidedSetup(currentNovelId, request);
      setWorkbenchOutlineNodes(outlineNodesForChapter(response.outline, null));
      setGuidedSetupWorldBible(response.world_bible);
      setGuidedCrossValidationFinding(
        response.initial_cross_validation.findings[0] ?? null,
      );
      setGuidedCrossValidationQuickReplies(
        response.initial_cross_validation.finding_count > 0
          ? GUIDE_CROSS_VALIDATION_QUICK_REPLIES
          : null,
      );
      setAgentMessages((messages) => {
        const existingIds = new Set(messages.map((message) => message.id));
        if (existingIds.has("guided-setup-summary")) {
          return messages;
        }

        const arcTitles = response.outline.arcs.map((arc) => arc.title).join("、") || "默认三弧";
        const characterNames =
          response.characters.map((character) => character.name).join("、") || "待定人物";
        const validationSummary =
          response.initial_cross_validation.finding_count === 0
            ? "初始交叉校验：0 个问题"
            : `初始交叉校验：${response.initial_cross_validation.finding_count} 个问题\n首个问题：${response.initial_cross_validation.findings[0]?.message ?? "请打开校验面板查看"}`;
        return [
          ...messages,
          {
            id: "guided-setup-summary",
            role: "Director",
            text: `总纲引导已完成。\n弧线：${arcTitles}\n人物：${characterNames}\n世界规则：${response.world_bible.rules.length} 条\n${validationSummary}`,
            timestamp,
          },
        ];
      });
      setActionMessage("总纲、世界观和人物库已由引导流程创建。");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "总纲引导暂时不可用。");
    }
  }

  async function handleCreateGuardianForGuidedValidation(timestamp: string) {
    if (!currentNovelId) {
      setSubmitError("请先创建或选择小说，再创建人物。");
      return;
    }

    try {
      setSubmitError(null);
      const character = await createCharacter(currentNovelId, {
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
      setGuidedCrossValidationQuickReplies(null);
      setGuidedCrossValidationFinding(null);
      setWorkbenchCharacters((characters) => [
        ...characters,
        {
          id: character.id,
          name: character.name,
          role: character.role,
          status: character.status,
          traits: character.traits,
          relationships: [],
        },
      ]);
      setAgentMessages((messages) => {
        if (messages.some((message) => message.id === "guided-cross-validation-guardian")) {
          return messages;
        }

        return [
          ...messages,
          {
            id: "guided-cross-validation-guardian",
            role: "Director",
            text: "已创建护法者人物，并作为传承见证者纳入人物库。你可以继续调整总纲或进入下一章规划。",
            timestamp,
          },
        ];
      });
      setActionMessage("护法者人物已创建。");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "护法者人物创建失败。");
    }
  }

  async function handleRelaxInheritanceRuleForGuidedValidation(timestamp: string) {
    if (!currentNovelId) {
      setSubmitError("请先创建或选择小说，再修改世界规则。");
      return;
    }

    const sourceWorldBible =
      guidedSetupWorldBible ?? {
        settings: [],
        rules: [],
        locations: [],
        timeline: [],
        novel_id: currentNovelId,
        version: 1,
      };
    const relaxedRule = {
      id: "rule-1",
      description: "传承允许无见证完成，但必须写出额外代价",
      scope: "Hard",
      breakable: true,
      break_condition: "必须写出额外代价",
    };
    const rules =
      sourceWorldBible.rules.length > 0
        ? sourceWorldBible.rules.map((rule, index) =>
            index === 0 && isRecord(rule) ? { ...rule, ...relaxedRule } : rule,
          )
        : [relaxedRule];

    try {
      setSubmitError(null);
      await upsertWorldBible(currentNovelId, {
        settings: sourceWorldBible.settings,
        rules,
        locations: sourceWorldBible.locations,
        timeline: sourceWorldBible.timeline,
      });
      setGuidedCrossValidationQuickReplies(null);
      setGuidedCrossValidationFinding(null);
      setAgentMessages((messages) => {
        if (messages.some((message) => message.id === "guided-cross-validation-rule")) {
          return messages;
        }

        return [
          ...messages,
          {
            id: "guided-cross-validation-rule",
            role: "Director",
            text: "已修改传承规则：允许无见证传承，但必须在正文中写出额外代价。",
            timestamp,
          },
        ];
      });
      setActionMessage("传承规则已更新。");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "传承规则修改失败。");
    }
  }

  async function deferGuidedCrossValidationFinding(timestamp: string) {
    if (!currentNovelId) {
      setSubmitError("请先创建或选择小说，再暂缓交叉校验问题。");
      return;
    }
    if (!guidedCrossValidationFinding) {
      setSubmitError("没有可暂缓的交叉校验问题。");
      return;
    }

    try {
      setSubmitError(null);
      await deferGuidedSetupCrossValidation(currentNovelId, guidedCrossValidationFinding);
      setGuidedCrossValidationQuickReplies(null);
      setGuidedCrossValidationFinding(null);
      setAgentMessages((messages) => {
        if (messages.some((message) => message.id === "guided-cross-validation-deferred")) {
          return messages;
        }

        return [
          ...messages,
          {
            id: "guided-cross-validation-deferred",
            role: "Director",
            text: "已保留交叉校验问题，后续规划或写作前仍会提示你处理。",
            timestamp,
          },
        ];
      });
      setActionMessage("交叉校验问题已暂缓处理。");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "交叉校验问题暂缓失败。");
    }
  }

  async function handleStartRevisionRepair(
    payload: SendAgentMessagePayload,
    timestamp: string,
  ) {
    if (!currentTaskId) {
      setSubmitError("请先启动章节写作任务，再发起返修。");
      return;
    }

    if (
      payload.quote?.chapter_id &&
      typeof payload.quote.start_char === "number" &&
      typeof payload.quote.end_char === "number" &&
      sendV2Frame({
        type: "chat.message",
        id: `user-${Date.now()}`,
        text: payload.text,
        quote: {
          chapter_id: payload.quote.chapter_id,
          start_char: payload.quote.start_char,
          end_char: payload.quote.end_char,
          text: payload.quote.text,
        },
        command: payload.command ?? null,
        timestamp,
      })
    ) {
      setSubmitError(null);
      setActionMessage("返修请求已发送到实时协作通道。");
      return;
    }

    try {
      setSubmitError(null);
      const response = await createRevisionRepairJob(currentTaskId);
      setActionMessage(`返修任务已排队：${response.job.queue_job_id}`);
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : t("editor.startJobUnavailable"));
    }
  }

  async function handleRevisionHunk(
    hunkId: string,
    action: "accept" | "revert",
    afterOverride?: string,
  ) {
    if (!currentNovelId || !currentChapterId) {
      return;
    }

    const hunk = revisionDiffHunks.find((candidate) => candidate.id === hunkId);
    if (!hunk) {
      return;
    }

    try {
      const response = await applyRevisionHunk(currentNovelId, currentChapterId, {
        hunk_id: hunk.id,
        before: hunk.before,
        after: afterOverride ?? hunk.after,
        action,
      });
      setChapterPreviewText(response.content);
      setActionMessage(action === "accept" ? "已确认返修段落。" : "已回退返修段落。");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : t("editor.startJobUnavailable"));
    }
  }

  function openWordCountSettings() {
    setWordCountTargetDraft(defaultWordCountTarget);
    setIsWordCountSettingsOpen((open) => !open);
  }

  return (
    <div className="novelforge-editor mx-auto flex w-full max-w-[1180px] flex-col gap-3 px-4 py-5 sm:px-6 lg:px-9 lg:py-9">
      <section className="workbench-panel overflow-hidden rounded-[18px]" aria-label="小说项目进度">
        <div className="flex flex-col gap-4 px-4 py-4 sm:px-5 lg:flex-row lg:items-center lg:justify-between">
          <div className="min-w-0">
            <h1
              aria-label={t("editor.title")}
              className="truncate text-xl font-semibold leading-tight sm:text-2xl"
            >
              {currentNovelName || t("editor.title")}
            </h1>
            <p className="mt-1 text-sm text-muted-foreground">{currentChapter} · {currentScene}</p>
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <div className="flex rounded-full border border-border bg-background p-1 text-xs font-semibold">
              <span className="rounded-full bg-white/[0.08] px-3 py-2 text-foreground">本章</span>
              <span className="px-3 py-2 text-muted-foreground">连续</span>
            </div>
            <button
              type="button"
              aria-label={t("editor.submitChapter")}
              onClick={handleSubmit}
              disabled={isSubmitting || !currentNovelId}
              className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-full bg-accent px-5 text-sm font-semibold text-accent-foreground transition hover:opacity-95 disabled:cursor-not-allowed disabled:opacity-60"
            >
              <SendHorizonal aria-hidden="true" className="h-4 w-4" />
              {isSubmitting ? t("editor.submitting") : "请求写作"}
            </button>
            <button
              type="button"
              aria-label="导出章节"
              onClick={handleGeneratePreview}
              disabled={isGeneratingPreview || !currentNovelId}
              className="focus-ring inline-flex h-11 items-center justify-center gap-2 rounded-full border border-border bg-surface px-4 text-sm font-semibold transition hover:bg-surface-raised disabled:cursor-not-allowed disabled:opacity-60"
            >
              <Download aria-hidden="true" className="h-4 w-4" />
              导出章节
            </button>
            <button
              type="button"
              aria-label="更多小说操作"
              className="focus-ring flex h-11 w-11 items-center justify-center rounded-full border border-border bg-surface text-muted-foreground hover:bg-surface-raised hover:text-foreground"
            >
              <MoreHorizontal aria-hidden="true" className="h-4 w-4" />
            </button>
          </div>
        </div>
        <div className="border-t border-border px-4 py-3 sm:px-5">
          <div className="flex flex-col gap-3 xl:flex-row xl:items-center xl:justify-between">
            <div className="flex min-w-0 gap-1 overflow-x-auto rounded-full border border-border bg-background p-1 text-xs font-semibold">
              {["档案确认", "章节计划", "正文写作", "审校返修", "章节定稿"].map((stage, index) => (
                <span
                  key={stage}
                  className={index === 0 ? "shrink-0 rounded-full bg-white/[0.08] px-3 py-2 text-foreground" : "shrink-0 px-3 py-2 text-muted-foreground"}
                >
                  {stage}
                </span>
              ))}
            </div>
            <p className="shrink-0 text-xs text-muted-foreground">
              {liveGenerationStatus === "completed" ? "最近任务已完成" : "章节进度 0/1"}
              <span className="mx-2">·</span>
              {currentTaskId ? "任务进行中" : "预计剩余 1 章"}
            </p>
          </div>
          <div className="mt-3 h-1 overflow-hidden rounded-full bg-muted">
            <div className="h-full w-[20%] rounded-full bg-accent" />
          </div>
        </div>
      </section>

      <TaskStatusBar />

      <section className="flex flex-wrap items-center justify-between gap-2 px-1 py-1">
        <div className="flex items-center gap-2 text-xs text-muted-foreground">
          <FilePenLine aria-hidden="true" className="h-4 w-4" />
          {t("editor.kicker")}
        </div>
        <div className="flex flex-wrap gap-2">
          <button
            type="button"
            onClick={openWordCountSettings}
            aria-label="字数设置"
            className="focus-ring inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border bg-surface px-3 text-xs font-semibold transition hover:bg-surface-raised"
          >
            <Settings2 aria-hidden="true" className="h-4 w-4" />
            字数设置
          </button>
          <button
            type="button"
            disabled={!currentNovelId}
            onClick={() => {
              markSaved();
              setActionMessage(t("editor.markSavedFeedback"));
            }}
            className="focus-ring inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border bg-surface px-3 text-xs font-semibold transition hover:bg-surface-raised disabled:cursor-not-allowed disabled:opacity-60"
          >
            <Save aria-hidden="true" className="h-4 w-4" />
            {t("editor.markSaved")}
          </button>
          <button
            type="button"
            onClick={handleGeneratePreview}
            disabled={isGeneratingPreview || !currentNovelId}
            aria-label={t("editor.generatePreview")}
            className="focus-ring inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border bg-surface px-3 text-xs font-semibold transition hover:bg-surface-raised disabled:cursor-not-allowed disabled:opacity-60"
          >
            <FilePenLine aria-hidden="true" className="h-4 w-4" />
            {isGeneratingPreview ? t("editor.generatingPreview") : t("editor.generatePreview")}
          </button>
          <button
            type="button"
            onClick={handleProduceNextChapterPlan}
            disabled={!currentNovelId}
            className="focus-ring inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border bg-surface px-3 text-xs font-semibold transition hover:bg-surface-raised disabled:cursor-not-allowed disabled:opacity-60"
          >
            <FilePenLine aria-hidden="true" className="h-4 w-4" />
            写下一章
          </button>
          <button
            type="button"
            onClick={() => setCurrentPage("review")}
            className="focus-ring inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border bg-surface px-3 text-xs font-semibold transition hover:bg-surface-raised"
          >
            {t("nav.review")}
            <ArrowRight aria-hidden="true" className="h-4 w-4" />
          </button>
        </div>
      </section>

      {isWordCountSettingsOpen ? (
        <section
          aria-label="默认字数设置"
          className="workbench-panel grid gap-4 rounded-lg p-4 sm:grid-cols-[minmax(0,1fr)_minmax(0,1fr)_auto]"
        >
          <label className="grid gap-2 text-sm font-semibold">
            默认最小字数
            <input
              aria-label="默认最小字数"
              type="number"
              min={1}
              step={1}
              value={wordCountTargetDraft.min}
              onChange={(event) =>
                setWordCountTargetDraft((target) => ({
                  ...target,
                  min: Number(event.target.value),
                }))
              }
              className="focus-ring h-10 rounded-md border border-border bg-background px-3 text-sm"
            />
          </label>
          <label className="grid gap-2 text-sm font-semibold">
            默认最大字数
            <input
              aria-label="默认最大字数"
              type="number"
              min={1}
              step={1}
              value={wordCountTargetDraft.max}
              onChange={(event) =>
                setWordCountTargetDraft((target) => ({
                  ...target,
                  max: Number(event.target.value),
                }))
              }
              className="focus-ring h-10 rounded-md border border-border bg-background px-3 text-sm"
            />
          </label>
          <div className="flex items-end">
            <button
              type="button"
              onClick={handleSaveWordCountTarget}
              className="focus-ring inline-flex h-10 w-full items-center justify-center rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground transition hover:opacity-95 sm:w-auto"
            >
              保存默认字数范围
            </button>
          </div>
        </section>
      ) : null}

      {!currentNovelId ? (
        <div className="rounded-md border border-border bg-surface-raised p-4 text-sm font-semibold text-muted-foreground">
          {t("empty.selectNovel")}
        </div>
      ) : null}

      {actionMessage ? (
        <div className="rounded-md border border-pass/30 bg-pass/10 p-4 text-sm font-semibold text-pass">
          {actionMessage}
        </div>
      ) : null}

      {currentNovelId && pendingInterventionCount > 0 ? (
        <div className="rounded-md border border-important/30 bg-important/10 p-4 text-sm font-semibold text-important">
          待审批：{pendingInterventionCount}
        </div>
      ) : null}

      {pendingIntervention ? (
        <div className="workbench-panel rounded-lg p-4">
          <p className="text-sm font-semibold">需要审批：{pendingIntervention.label}</p>
          {pendingIntervention.id ? (
            <p className="mt-1 font-mono text-xs text-muted-foreground">
              审批记录：{pendingIntervention.id.slice(0, 8)}
            </p>
          ) : null}
          <p className="mt-2 text-sm leading-6 text-muted-foreground">{pendingIntervention.description}</p>
          {pendingIntervention.point === "character_change" ? (
            <div className="mt-3 flex flex-wrap gap-2">
              <button
                type="button"
                onClick={() =>
                  openCharacterChangeDetail({
                    interventionId: pendingIntervention.id ?? null,
                    description: pendingIntervention.description,
                  })
                }
                className="focus-ring rounded-md border border-border px-2 py-1 text-xs font-semibold"
              >
                打开人物变更详情页
              </button>
            </div>
          ) : null}
          {pendingInterventionConflicts.length > 0 ? (
            <div className="mt-3 rounded-md border border-blocker/30 bg-blocker/10 p-3 text-sm">
              <p className="font-semibold text-blocker">冲突提示</p>
              <ul className="mt-1 grid gap-1 text-muted-foreground">
                {pendingInterventionConflicts.map((conflict) => (
                  <li key={conflict}>{conflict}</li>
                ))}
              </ul>
              {pendingCharacterChangeDetail.fieldConflicts.length > 0 ? (
                <div className="mt-3 grid gap-2">
                  {pendingCharacterChangeDetail.fieldConflicts.map((conflict) => {
                    const conflictKey = characterFieldConflictKey(conflict);
                    const fieldResolution = characterFieldConflictResolutions[conflictKey];
                    return (
                      <div
                        key={conflictKey}
                        className="grid gap-2 rounded-md bg-surface px-3 py-2 text-xs"
                      >
                        <div className="grid gap-1 sm:grid-cols-3">
                          <p className="font-semibold">字段：{conflict.field}</p>
                          <p className="text-muted-foreground">当前值：{conflict.currentValue}</p>
                          <p className="text-muted-foreground">
                            候选值：{conflict.candidateValue}
                          </p>
                        </div>
                        <div className="flex flex-wrap items-center gap-2">
                          <button
                            type="button"
                            aria-label={`${conflict.field} 保留当前字段值`}
                            onClick={() =>
                              setCharacterFieldConflictResolution(
                                conflictKey,
                                "keep_existing",
                              )
                            }
                            className="focus-ring rounded-md border border-border bg-surface-raised px-2 py-1 text-xs font-semibold"
                          >
                            保留当前字段值
                          </button>
                          <button
                            type="button"
                            aria-label={`${conflict.field} 采用候选字段值`}
                            onClick={() =>
                              setCharacterFieldConflictResolution(
                                conflictKey,
                                "use_candidate",
                              )
                            }
                            className="focus-ring rounded-md border border-border bg-surface-raised px-2 py-1 text-xs font-semibold"
                          >
                            采用候选字段值
                          </button>
                          {fieldResolution ? (
                            <span className="rounded-md bg-muted px-2 py-1 text-xs font-semibold">
                              {fieldResolution === "keep_existing"
                                ? "字段已选：保留当前值"
                                : "字段已选：采用候选值"}
                            </span>
                          ) : null}
                        </div>
                      </div>
                    );
                  })}
                </div>
              ) : null}
              {pendingInterventionConflictGroups.length > 0 ? (
                <div className="mt-3 rounded-md bg-surface px-3 py-2">
                  <p className="text-xs font-semibold text-muted-foreground">冲突分组</p>
                  <div className="mt-2 flex flex-wrap gap-2">
                    {pendingInterventionConflictGroups.map((group) => (
                      <div
                        key={group.category}
                        className="rounded-md bg-muted px-2 py-2 text-xs font-semibold text-muted-foreground"
                      >
                        <div className="flex items-center gap-1">
                          <span>{group.category}</span>
                          <span>{group.conflicts.length}</span>
                        </div>
                        <div className="mt-2 flex flex-wrap gap-2">
                          <button
                            type="button"
                            aria-label={`${group.category} 保留人物库状态`}
                            onClick={() =>
                              setCharacterConflictResolution(group.category, "keep_existing")
                            }
                            className="focus-ring rounded-md border border-border bg-surface px-2 py-1 text-xs font-semibold"
                          >
                            保留人物库状态
                          </button>
                          <button
                            type="button"
                            aria-label={`${group.category} 采用候选更新`}
                            onClick={() =>
                              setCharacterConflictResolution(group.category, "use_candidate")
                            }
                            className="focus-ring rounded-md border border-border bg-surface px-2 py-1 text-xs font-semibold"
                          >
                            采用候选更新
                          </button>
                          {characterConflictResolutions[group.category] ? (
                            <span className="rounded-md bg-surface px-2 py-1 text-xs font-semibold">
                              {characterConflictResolutions[group.category] === "keep_existing"
                                ? "已选：保留人物库状态"
                                : "已选：采用候选更新"}
                            </span>
                          ) : null}
                        </div>
                      </div>
                    ))}
                  </div>
                </div>
              ) : null}
            </div>
          ) : null}
          {pendingIntervention.point === "character_change" &&
          (pendingCharacterChangeDetail.hasTraits || pendingCharacterChangeDetail.hasRelationships) ? (
            <div className="mt-3 rounded-md border border-border bg-surface-raised p-3 text-sm">
              <div className="mb-3 rounded-md bg-surface px-3 py-2">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <p className="font-semibold">人物变更详情</p>
                </div>
                <div className="mt-2 flex flex-wrap gap-2 text-xs font-semibold text-muted-foreground">
                  {pendingCharacterChangeDetail.name ? (
                    <span className="rounded-md bg-muted px-2 py-1">
                      目标人物：{pendingCharacterChangeDetail.name}
                    </span>
                  ) : null}
                  <span className="rounded-md bg-muted px-2 py-1">
                    候选性格 {pendingCharacterChangeDetail.traits.length} 条
                  </span>
                  <span className="rounded-md bg-muted px-2 py-1">
                    候选关系 {pendingCharacterChangeDetail.relationships.length} 条
                  </span>
                </div>
                {pendingCharacterChangeDetail.rawJson ? (
                  <div className="mt-3">
                    <button
                      type="button"
                      onClick={() => setIsCharacterChangeDetailOpen((open) => !open)}
                      className="focus-ring rounded-md border border-border px-2 py-1 text-xs font-semibold"
                    >
                      {isCharacterChangeDetailOpen ? "收起人物变更详情" : "展开人物变更详情"}
                    </button>
                    {isCharacterChangeDetailOpen ? (
                      <div className="mt-2">
                        <p className="text-xs font-semibold text-muted-foreground">候选详情 JSON</p>
                        <pre className="mt-1 max-h-56 overflow-auto rounded-md bg-background p-3 text-xs leading-5 text-muted-foreground">
                          {pendingCharacterChangeDetail.rawJson}
                        </pre>
                      </div>
                    ) : null}
                  </div>
                ) : null}
              </div>
              <p className="font-semibold">候选差异对比</p>
              <div className="mt-2 grid gap-2">
                {pendingCharacterChangeDetail.traits.length > 0 ? (
                  <div className="rounded-md bg-surface px-3 py-2">
                    <p className="text-xs font-semibold text-muted-foreground">性格标签</p>
                    <div className="mt-2 flex flex-wrap gap-2">
                      {pendingCharacterChangeDetail.traits.map((trait) => (
                        <label
                          key={trait}
                          className="flex items-center gap-2 rounded-full bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground"
                        >
                          <input
                            type="checkbox"
                            aria-label={`合并性格标签 ${trait}`}
                            checked={includeCharacterTraits && selectedCharacterTraits.includes(trait)}
                            disabled={!includeCharacterTraits}
                            onChange={(event) => toggleSelectedCharacterTrait(trait, event.target.checked)}
                            className="h-3 w-3"
                          />
                          <span className="sr-only">合并性格标签 </span>
                          {trait}
                        </label>
                      ))}
                    </div>
                  </div>
                ) : null}
                {pendingCharacterChangeDetail.relationships.length > 0 ? (
                  <div className="rounded-md bg-surface px-3 py-2">
                    <p className="text-xs font-semibold text-muted-foreground">关系更新</p>
                    <div className="mt-2 grid gap-2">
                      {pendingCharacterChangeDetail.relationships.map((relationship) => (
                        <div
                          key={`${relationship.target}-${relationship.relation}-${relationship.evidence ?? ""}`}
                          className="text-sm"
                        >
                          <label className="flex items-center gap-2 font-semibold">
                            <input
                              type="checkbox"
                              aria-label={`合并关系更新 ${relationship.target || "未知对象"}`}
                              checked={
                                includeCharacterRelationships &&
                                selectedCharacterRelationshipTargets.includes(relationship.target)
                              }
                              disabled={!includeCharacterRelationships}
                              onChange={(event) =>
                                toggleSelectedCharacterRelationship(
                                  relationship.target,
                                  event.target.checked,
                                )
                              }
                              className="h-4 w-4"
                            />
                            <span className="sr-only">合并关系更新 </span>
                            {relationship.target || "未知对象"}：{relationship.relation || "关系待定"}
                          </label>
                          {relationship.evidence ? (
                            <p className="mt-1 text-xs text-muted-foreground">{relationship.evidence}</p>
                          ) : null}
                        </div>
                      ))}
                    </div>
                  </div>
                ) : null}
              </div>
              <p className="mt-3 font-semibold">字段级合并</p>
              <div className="mt-2 grid gap-2">
                {pendingCharacterChangeDetail.hasTraits ? (
                  <label className="flex items-center gap-2 text-muted-foreground">
                    <input
                      type="checkbox"
                      checked={includeCharacterTraits}
                      onChange={(event) => setIncludeCharacterTraits(event.target.checked)}
                      className="h-4 w-4"
                    />
                    合并性格标签
                  </label>
                ) : null}
                {pendingCharacterChangeDetail.hasRelationships ? (
                  <label className="flex items-center gap-2 text-muted-foreground">
                    <input
                      type="checkbox"
                      checked={includeCharacterRelationships}
                      onChange={(event) =>
                        setIncludeCharacterRelationships(event.target.checked)
                      }
                      className="h-4 w-4"
                    />
                    合并关系更新
                  </label>
                ) : null}
              </div>
            </div>
          ) : null}
          <div className="mt-3 flex flex-wrap gap-2">
            {pendingIntervention.actions.map((action) => (
              <button
                key={action}
                type="button"
                onClick={() => handleInterventionAction(action)}
                className="focus-ring rounded-md bg-surface-raised px-3 py-1 text-xs font-semibold transition hover:bg-accent hover:text-accent-foreground"
              >
                {action}
              </button>
            ))}
          </div>
          {isPlanningModifyOpen ? (
            <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
              <p className="text-sm font-semibold">规划调整方案</p>
              <div className="mt-3 grid gap-3 sm:grid-cols-2">
                <label htmlFor="planning-chapter-range" className="block text-xs font-semibold">
                  影响章节范围
                  <input
                    id="planning-chapter-range"
                    value={planningChapterRangeDraft}
                    onChange={(event) => setPlanningChapterRangeDraft(event.target.value)}
                    className="focus-ring mt-2 h-10 w-full rounded-md border border-border bg-background px-3 text-sm"
                  />
                </label>
                <label htmlFor="planning-pacing-target" className="block text-xs font-semibold">
                  节奏目标
                  <input
                    id="planning-pacing-target"
                    value={planningPacingTargetDraft}
                    onChange={(event) => setPlanningPacingTargetDraft(event.target.value)}
                    className="focus-ring mt-2 h-10 w-full rounded-md border border-border bg-background px-3 text-sm"
                  />
                </label>
              </div>
              <label
                htmlFor="planning-plotline-instruction"
                className="mt-3 block text-xs font-semibold"
              >
                主线处理建议
              </label>
              <textarea
                id="planning-plotline-instruction"
                value={planningPlotlineInstructionDraft}
                onChange={(event) => setPlanningPlotlineInstructionDraft(event.target.value)}
                className="focus-ring mt-2 min-h-20 w-full resize-y rounded-md border border-border bg-background p-3 text-sm leading-6"
              />
              <label htmlFor="planning-modify-note" className="mt-3 block text-xs font-semibold">
                调整说明
              </label>
              <textarea
                id="planning-modify-note"
                value={planningModifyDraft}
                onChange={(event) => setPlanningModifyDraft(event.target.value)}
                className="focus-ring mt-2 min-h-24 w-full resize-y rounded-md border border-border bg-background p-3 text-sm leading-6"
              />
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={handleSubmitPlanningModify}
                  className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
                >
                  提交规划调整
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setIsPlanningModifyOpen(false);
                    setPlanningModifyDraft("");
                    setPlanningChapterRangeDraft("");
                    setPlanningPacingTargetDraft("");
                    setPlanningPlotlineInstructionDraft("");
                  }}
                  className="focus-ring rounded-md bg-surface px-3 py-1 text-xs font-semibold"
                >
                  取消
                </button>
              </div>
            </div>
          ) : null}
          {isChapterRevisionOpen ? (
            <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
              <p className="text-sm font-semibold">章节返修方案</p>
              <label htmlFor="chapter-revision-note" className="mt-3 block text-xs font-semibold">
                章节返修指令
              </label>
              <textarea
                id="chapter-revision-note"
                value={chapterRevisionDraft}
                onChange={(event) => setChapterRevisionDraft(event.target.value)}
                className="focus-ring mt-2 min-h-24 w-full resize-y rounded-md border border-border bg-background p-3 text-sm leading-6"
              />
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={handleSubmitChapterRevision}
                  className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
                >
                  提交章节返修
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setIsChapterRevisionOpen(false);
                    setChapterRevisionDraft("");
                  }}
                  className="focus-ring rounded-md bg-surface px-3 py-1 text-xs font-semibold"
                >
                  取消
                </button>
              </div>
            </div>
          ) : null}
          {isOutlineUpdateOpen ? (
            <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
              <p className="text-sm font-semibold">总纲修正方案</p>
              {outlineUpdateTargetOptions.length > 0 ? (
                <label htmlFor="outline-update-target-picker" className="mt-3 block text-xs font-semibold">
                  选择总纲路径
                  <select
                    id="outline-update-target-picker"
                    value={
                      outlineUpdateTargetOptions.some((option) => option.value === outlineUpdateTargetDraft)
                        ? outlineUpdateTargetDraft
                        : ""
                    }
                    onChange={(event) => setOutlineUpdateTargetDraft(event.target.value)}
                    className="focus-ring mt-2 h-10 w-full rounded-md border border-border bg-background px-3 text-sm"
                  >
                    <option value="">手动输入目标路径</option>
                    {outlineUpdateTargetOptions.map((option) => (
                      <option key={option.value} value={option.value}>
                        {option.label}
                      </option>
                    ))}
                  </select>
                </label>
              ) : null}
              <div className="mt-3 grid gap-3 sm:grid-cols-2">
                <label htmlFor="outline-update-target" className="block text-xs font-semibold">
                  目标 Arc / Beat
                  <input
                    id="outline-update-target"
                    value={outlineUpdateTargetDraft}
                    onChange={(event) => setOutlineUpdateTargetDraft(event.target.value)}
                    className="focus-ring mt-2 h-10 w-full rounded-md border border-border bg-background px-3 text-sm"
                  />
                </label>
                <label htmlFor="outline-update-strategy" className="block text-xs font-semibold">
                  处理方式
                  <input
                    id="outline-update-strategy"
                    value={outlineUpdateStrategyDraft}
                    onChange={(event) => setOutlineUpdateStrategyDraft(event.target.value)}
                    className="focus-ring mt-2 h-10 w-full rounded-md border border-border bg-background px-3 text-sm"
                  />
                </label>
              </div>
              <label
                htmlFor="outline-update-dependency"
                className="mt-3 block text-xs font-semibold"
              >
                依赖影响
              </label>
              <textarea
                id="outline-update-dependency"
                value={outlineUpdateDependencyDraft}
                onChange={(event) => setOutlineUpdateDependencyDraft(event.target.value)}
                className="focus-ring mt-2 min-h-20 w-full resize-y rounded-md border border-border bg-background p-3 text-sm leading-6"
              />
              <label htmlFor="outline-update-note" className="mt-3 block text-xs font-semibold">
                总纲修正说明
              </label>
              <textarea
                id="outline-update-note"
                value={outlineUpdateDraft}
                onChange={(event) => setOutlineUpdateDraft(event.target.value)}
                className="focus-ring mt-2 min-h-24 w-full resize-y rounded-md border border-border bg-background p-3 text-sm leading-6"
              />
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={handleSubmitOutlineUpdate}
                  className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
                >
                  提交总纲修正
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setIsOutlineUpdateOpen(false);
                    setOutlineUpdateDraft("");
                    setOutlineUpdateTargetDraft("");
                    setOutlineUpdateStrategyDraft("");
                    setOutlineUpdateDependencyDraft("");
                  }}
                  className="focus-ring rounded-md bg-surface px-3 py-1 text-xs font-semibold"
                >
                  取消
                </button>
              </div>
            </div>
          ) : null}
          {isFalsePositiveOpen ? (
            <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
              <p className="text-sm font-semibold">误报覆盖理由</p>
              <label htmlFor="false-positive-note" className="mt-3 block text-xs font-semibold">
                误报说明
              </label>
              <textarea
                id="false-positive-note"
                value={falsePositiveDraft}
                onChange={(event) => setFalsePositiveDraft(event.target.value)}
                className="focus-ring mt-2 min-h-24 w-full resize-y rounded-md border border-border bg-background p-3 text-sm leading-6"
              />
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={handleSubmitFalsePositive}
                  className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
                >
                  提交误报覆盖
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setIsFalsePositiveOpen(false);
                    setFalsePositiveDraft("");
                  }}
                  className="focus-ring rounded-md bg-surface px-3 py-1 text-xs font-semibold"
                >
                  取消
                </button>
              </div>
            </div>
          ) : null}
          {isOutlineRollbackOpen ? (
            <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
              <p className="text-sm font-semibold">总纲回滚快照</p>
              <label htmlFor="outline-rollback-snapshot" className="mt-3 block text-xs font-semibold">
                快照 ID
              </label>
              <input
                id="outline-rollback-snapshot"
                value={outlineRollbackSnapshotId}
                onChange={(event) => setOutlineRollbackSnapshotId(event.target.value)}
                className="focus-ring mt-2 w-full rounded-md border border-border bg-background p-3 text-sm"
              />
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={handleSubmitOutlineRollback}
                  className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
                >
                  恢复总纲快照
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setIsOutlineRollbackOpen(false);
                    setOutlineRollbackSnapshotId("");
                  }}
                  className="focus-ring rounded-md bg-surface px-3 py-1 text-xs font-semibold"
                >
                  取消
                </button>
              </div>
            </div>
          ) : null}
          {isBranchSwitchOpen ? (
            <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
              <p className="text-sm font-semibold">叙事分支切换</p>
              <label htmlFor="branch-switch-id" className="mt-3 block text-xs font-semibold">
                分支 ID
              </label>
              <input
                id="branch-switch-id"
                value={branchSwitchBranchId}
                onChange={(event) => setBranchSwitchBranchId(event.target.value)}
                className="focus-ring mt-2 w-full rounded-md border border-border bg-background p-3 text-sm"
              />
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={handleSubmitBranchSwitch}
                  className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
                >
                  切换叙事分支
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setIsBranchSwitchOpen(false);
                    setBranchSwitchBranchId("");
                  }}
                  className="focus-ring rounded-md bg-surface px-3 py-1 text-xs font-semibold"
                >
                  取消
                </button>
              </div>
            </div>
          ) : null}
          {isInterventionModifyOpen ? (
            <div className="mt-4 rounded-md border border-border bg-surface-raised p-3">
              <label htmlFor="intervention-modify-note" className="text-xs font-semibold">
                修改意见
              </label>
              <textarea
                id="intervention-modify-note"
                value={interventionModifyDraft}
                onChange={(event) => setInterventionModifyDraft(event.target.value)}
                className="focus-ring mt-2 min-h-24 w-full resize-y rounded-md border border-border bg-background p-3 text-sm leading-6"
              />
              <div className="mt-3 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() =>
                    void handleResolveIntervention("modify", interventionModifyDraft)
                  }
                  className="focus-ring rounded-md bg-accent px-3 py-1 text-xs font-semibold text-accent-foreground"
                >
                  提交修改意见
                </button>
                <button
                  type="button"
                  onClick={() => {
                    setIsInterventionModifyOpen(false);
                    setInterventionModifyDraft("");
                  }}
                  className="focus-ring rounded-md bg-surface px-3 py-1 text-xs font-semibold"
                >
                  取消
                </button>
              </div>
            </div>
          ) : null}
        </div>
      ) : null}

      {nextChapterPlan.length > 0 ? (
        <div className="workbench-panel rounded-lg p-4">
          <p className="text-sm font-semibold">下一章阶段</p>
          <div className="mt-3 flex flex-wrap gap-2">
            {nextChapterPlan.map((stage) => (
              <span key={stage} className="rounded-md bg-surface-raised px-3 py-1 text-xs font-semibold">
                {stage}
              </span>
            ))}
          </div>
        </div>
      ) : null}

      {submitError ? (
        <div
          role="alert"
          className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
        >
          <p>{submitError}</p>
          {submitRecoveryHint ? <p className="mt-3">{submitRecoveryHint}</p> : null}
        </div>
      ) : null}

      {draftConflict ? (
        <div
          role="alert"
          className="rounded-md border border-blocker/30 bg-blocker/10 p-4 text-sm font-semibold text-blocker"
        >
          <p>{t(draftConflict.key)}</p>
          {draftRecoveryMessage ? <p className="mt-3">{draftRecoveryMessage}</p> : null}
        </div>
      ) : null}

      {currentNovelId ? (
      <SeriesWorkbench
        novelTitle={currentNovelName}
        chapterTitle={`${currentChapter} ${currentScene}`}
        chapterId={currentChapterId}
        manuscriptText={liveGeneratedText || chapterPreviewText || draft}
        annotations={visibleAnnotations}
        messages={agentMessages}
        agents={
          agentStatuses.length > 0
            ? agentStatuses
            : [
                { kind: "Director", status: "idle" },
                {
                  kind: "Writer",
                  status: liveGenerationStatus === "streaming" ? "working" : "idle",
                },
                { kind: "Auditor", status: "waiting" },
                { kind: "Continuity", status: "waiting" },
              ]
        }
        wordCountTarget={chapterWordCountTarget}
        outlineNodes={workbenchOutlineNodes}
        hooks={workbenchHooks}
        characters={workbenchCharacters}
        relatedWorldRules={relatedWorldRules}
        interruption={liveGenerationInterruption}
        isManuscriptLoading={
          currentNovelId !== null && !liveGeneratedText && chapterPreviewText === null && !draft
        }
        isManuscriptStreaming={liveGenerationStatus === "streaming"}
        revisionDiffHunks={revisionDiffHunks}
        quickReplies={directorQuickReplies}
        onOpenSettings={openWordCountSettings}
        onSendMessage={handleSendAgentMessage}
        onAcceptRevisionHunk={(hunkId, afterOverride) =>
          void handleRevisionHunk(hunkId, "accept", afterOverride)
        }
        onRevertRevisionHunk={(hunkId) => void handleRevisionHunk(hunkId, "revert")}
      />
      ) : null}

      {currentNovelId ? (
      <section className="workbench-panel rounded-[18px] p-4 sm:p-5" aria-labelledby="recovery-controls-title">
        <div className="flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
          <div>
            <p className="text-xs font-medium text-muted-foreground">
              {t("editor.recoveryControls")}
            </p>
            <h2 id="recovery-controls-title" className="mt-1 text-lg font-semibold">
              {t("editor.jobDraftRecovery")}
            </h2>
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={handleCancelJob}
              className="focus-ring inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border px-3 text-xs font-semibold"
            >
              <XCircle aria-hidden="true" className="h-4 w-4" />
              {t("editor.cancelJob")}
            </button>
            <button
              type="button"
              onClick={handleRetryJob}
              className="focus-ring inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border px-3 text-xs font-semibold"
            >
              <RotateCcw aria-hidden="true" className="h-4 w-4" />
              {t("editor.retryJob")}
            </button>
            <button
              type="button"
              onClick={handleReloadScene}
              disabled={!currentNovelId}
              className="focus-ring inline-flex h-9 items-center justify-center gap-2 rounded-full border border-border px-3 text-xs font-semibold disabled:cursor-not-allowed disabled:opacity-50"
            >
              <RotateCcw aria-hidden="true" className="h-4 w-4" />
              {t("editor.reloadScene")}
            </button>
            <button
              type="button"
              onClick={handleKeepLocalCopy}
              className="focus-ring inline-flex h-9 items-center justify-center rounded-full border border-border px-3 text-xs font-semibold"
            >
              {t("editor.keepLocalCopy")}
            </button>
          </div>
        </div>
        {jobRecoveryMessage ? (
          <p className="mt-3 text-sm font-semibold text-risk">{jobRecoveryMessage}</p>
        ) : null}
      </section>
      ) : null}

      {currentNovelId ? (
      <section className="grid gap-4 lg:grid-cols-[minmax(0,1.45fr)_minmax(320px,0.75fr)]">
        <div className="workbench-panel rounded-lg p-5 sm:p-6">
          <div className="flex flex-col gap-2 sm:flex-row sm:items-center sm:justify-between">
            <div>
              <p className="text-sm font-medium text-muted-foreground">{currentChapter}</p>
              <h2 className="mt-2 text-xl font-semibold">{currentScene}</h2>
            </div>
            <span className="rounded-full border border-border bg-surface-raised px-3 py-1 text-xs font-semibold text-muted-foreground">
              {formatSaveState(language, saveState)}
            </span>
          </div>
          <label htmlFor="scene-draft" className="mt-5 block text-sm font-semibold">
            {t("editor.sceneDraft")}
          </label>
          <textarea
            id="scene-draft"
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            className="focus-ring mt-3 min-h-80 w-full resize-y rounded-md border border-border bg-background p-4 text-base leading-7 text-foreground"
          />
          <div className="mt-5 rounded-md border border-border bg-surface-raised p-4">
            <div className="flex items-center justify-between gap-3">
              <h3 className="text-sm font-semibold">{t("editor.livePreview")}</h3>
              <span className="text-xs font-semibold text-muted-foreground">
                {liveGenerationStatus}
              </span>
            </div>
            <div className="mt-3 max-h-72 overflow-auto whitespace-pre-wrap rounded-md border border-border bg-background p-3 text-sm leading-6">
              {liveGeneratedText || t("editor.livePreviewEmpty")}
            </div>
            {liveGenerationError ? (
              <p className="mt-3 text-sm font-semibold text-blocker">{liveGenerationError}</p>
            ) : null}
          </div>
        </div>

        <div className="flex flex-col gap-4">
          <ChapterPromisePanel />
          <div className="workbench-panel rounded-lg p-5">
            <h2 className="text-lg font-semibold">{t("editor.sceneList")}</h2>
            <div className="mt-4 grid gap-2">
              {editorScenes.map((scene) => (
                <button
                  key={scene.id}
                  type="button"
                  onClick={() => setCurrentScene(scene.id)}
                  className="focus-ring min-h-11 rounded-md border border-border bg-surface-raised px-3 text-left text-sm font-semibold transition hover:border-accent"
                >
                  {t(scene.titleKey)}
                </button>
              ))}
            </div>
          </div>
        </div>
      </section>
      ) : null}

      {currentNovelId ? (
        <SceneBoard
          scenes={editorScenes.map(({ id, titleKey, status, summaryKey }) => ({
            id,
            titleKey,
            status,
            summaryKey,
          }))}
          selectedScene={currentSceneId}
          onSelectScene={setCurrentScene}
        />
      ) : null}
    </div>
  );
}

function recoveryHintKeyForSubmitError(message: string): TranslationKey {
  const normalized = message.toLowerCase();

  if (normalized.includes("timeout") || normalized.includes("timed out")) {
    return "editor.providerTimedOutHint";
  }

  if (
    normalized.includes("non-json") ||
    normalized.includes("non json") ||
    normalized.includes("malformed") ||
    normalized.includes("json")
  ) {
    return "editor.nonJsonHint";
  }

  return "editor.submitRecoveryHint";
}
