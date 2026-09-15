import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { FolderOpen, Plus } from "lucide-react";
import {
  WritingProgressHeader,
  type WorkbenchJob,
  type WritingMode,
} from "../components/WritingProgressHeader";
import {
  SeriesWorkbench,
  type AgentQuickReply,
  type AgentDecisionCard,
  type ManuscriptAnnotation,
  type RelatedWorldRule,
  type RevisionDiffHunk,
  type SendAgentMessagePayload,
  type WorkbenchCharacter,
  type WorkbenchCharacterRelationship,
  type WorkbenchChapter,
  type WorkbenchHook,
  type WorkbenchOutlineNode,
  type NovelStartMode,
  type SetupMode,
} from "../components/SeriesWorkbench";
import {
  applyRevisionHunk,
  getMasterOutline,
  getNovelSettings,
  getSceneDraft,
  getWorkbenchSnapshot,
  getLegacyWorkbenchSnapshot,
  getLegacyContextOverview,
  getLegacyContextDetails,
  getLegacyAgentFlow,
  getLegacyRuntimeActivity,
  listLegacyCharacters,
  listLegacyPlotlines,
  listLegacyChapters,
  listChapters,
  createNovelChapter,
  deleteNovelChapter,
  publishNovelChapter,
  cancelLegacyNovelJob,
  getLegacyNovelJob,
  resetLegacyNovelProject,
  sendLegacyAgentMessage,
  submitLegacyDecisionAction,
  writeLegacyNovelSeries,
  getGuidedSetupDraft,
  createCharacter,
  updateNovelChapter,
  createRevisionRepairJob,
  completeGuidedSetup,
  deferGuidedSetupCrossValidation,
  upsertGuidedSetupDraft,
  produceNextChapterPlan,
  resolveIntervention,
  saveSceneDraft,
  updateLegacyWritingFlow,
  getCreationReadiness,
  getCreationReadinessImpactMessages,
  getCreationReadinessMessages,
  upsertWorldBible,
  type CharacterResponse,
  type CreationReadiness,
  type CrossEntityFinding,
  type GuidedSetupRequest,
  type ChapterAnnotation,
  type MasterOutlineResponse,
  type ProduceNextChapterResponse,
  type WorldBibleResponse,
  type LegacyAgentMessage,
} from "../api/client";
import { NovelChapterExportControl } from "../components/NovelChapterExportControl";
import { navigateTo, requestCreateNovel } from "../app/navigation";
import { useI18n, type TranslationKey } from "../i18n";
import { useEditorStore } from "../stores/editorStore";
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

const DEFAULT_WORD_COUNT_TARGET: WordCountTarget = { min: 1800, max: 2400 };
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

// BIZ-06：乐观消息 id 用随机 UUID，避免同毫秒 Date.now() 冲突；
// 无 secure context 时回退到时间戳+随机数组合。
function createOptimisticMessageId(prefix: string): string {
  return (
    globalThis.crypto?.randomUUID?.() ??
    `${prefix}-${Date.now()}-${Math.random().toString(36).slice(2, 10)}`
  );
}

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

function isReadinessMessage(message: { id?: string; text?: string }) {
  return Boolean(
    message.id?.startsWith("opening-capability-degraded") ||
    message.text?.includes("创作能力处于降级状态") ||
    message.text?.includes("模型生成暂不可用") ||
    message.text?.includes("未列出的创作能力仍可正常使用"),
  );
}

// 终态任务的 WS 全量重放只会把旧正文重新灌进 liveGeneratedText，
// 快照加载时不为其建立实时通道（setCurrentTaskId 保持 null）。
const TERMINAL_JOB_STATUSES = new Set(["succeeded", "completed", "failed", "cancelled"]);

function isTerminalJobStatus(status: string): boolean {
  return TERMINAL_JOB_STATUSES.has(status);
}

function legacyAgentMessagesForEditor(
  messages: LegacyAgentMessage[],
) {
  return messages.map((message) => ({
    id: message.id,
    role: message.role === "user" ? "User" : "Director",
    text: message.body,
    quickReplies: message.quickReplies,
    questions: message.questions,
    timestamp: message.timestamp ?? "",
  }));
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
          rule_bindings: [
            {
              rule_id: "rule-1",
              binding_type: "cost",
              notes: "资源选择必须有代价",
            },
          ],
          first_appearance_chapter: 1,
          status: "active",
        },
      ],
      world_bible: {
        settings: [
          {
            kind: "survival",
            name: "末世生存规则",
            scarcity: "water-food-medicine",
          },
        ],
        rules: [
          {
            id: "rule-1",
            description: "资源消耗必须付出明确代价",
            scope: "Hard",
            breakable: false,
          },
        ],
        locations: [{ id: "loc-1", name: "废墟据点", kind: "settlement" }],
        timeline: [
          { era: "灾变第 0 天", event: "城市基础设施崩溃，幸存者开始聚集" },
        ],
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
        rules: [
          {
            id: "rule-1",
            description: "金手指能力不能无代价解决所有冲突",
            scope: "Hard",
          },
        ],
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
        rules: [
          {
            id: "rule-1",
            description: "关键线索必须在揭示前完成公平埋设",
            scope: "Hard",
          },
        ],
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
        rule_bindings: [
          { rule_id: "rule-1", binding_type: "cost", notes: "突破需付出寿命" },
        ],
        first_appearance_chapter: 1,
        status: "active",
      },
    ],
    world_bible: {
      settings: [
        {
          kind: "power",
          name: "标准修仙体系",
          levels: ["炼气", "筑基", "金丹", "元婴", "化神"],
        },
      ],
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

function guidedSetupRequestFromInterview(
  draft: GuidedInterviewDraft,
): GuidedSetupRequest {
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

function guidedInterviewDraftFromRecord(
  value: Record<string, unknown>,
): GuidedInterviewDraft {
  return {
    premise: typeof value.premise === "string" ? value.premise : undefined,
    characters:
      typeof value.characters === "string" ? value.characters : undefined,
    world: typeof value.world === "string" ? value.world : undefined,
    arcDecision:
      typeof value.arcDecision === "string" ? value.arcDecision : undefined,
  };
}

function countManuscriptWords(text: string): number {
  return text.replace(/\s/g, "").length;
}

// 与 SeriesWorkbench 头部字数展示原先使用的实现保持一致（按码点统计非空白字符）。
function countCharacters(value: string): number {
  return Array.from(value)
    .filter((character) => !/\s/.test(character))
    .length;
}

function formatElapsedTime(
  startedAt: number | undefined,
  completedAt: number,
): string {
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
  storedAnnotations.forEach((annotation) =>
    merged.set(annotation.id, annotation),
  );
  realtimeAnnotations.forEach((annotation) =>
    merged.set(annotation.id, annotation),
  );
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
    if (
      !isRecord(character) ||
      typeof character.id !== "string" ||
      typeof character.name !== "string"
    ) {
      return [];
    }
    const relationships = Array.isArray(character.relationships)
      ? character.relationships.flatMap(
          (relationship): WorkbenchCharacterRelationship[] => {
            if (
              !isRecord(relationship) ||
              typeof relationship.target !== "string"
            ) {
              return [];
            }
            return [
              {
                target: relationship.target,
                type:
                  typeof relationship.type === "string"
                    ? relationship.type
                    : undefined,
                description:
                  typeof relationship.description === "string"
                    ? relationship.description
                    : undefined,
              },
            ];
          },
        )
      : [];

    return [
      {
        id: character.id,
        name: character.name,
        role: typeof character.role === "string" ? character.role : undefined,
        status:
          typeof character.status === "string" ? character.status : undefined,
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
    if (
      !isRecord(plotline) ||
      typeof plotline.id !== "string" ||
      typeof plotline.name !== "string"
    ) {
      return [];
    }
    return [
      {
        id: plotline.id,
        description: plotline.name,
        status:
          typeof plotline.status === "string" ? plotline.status : undefined,
      },
    ];
  });
}

function isAgentDecisionCard(value: unknown): value is AgentDecisionCard {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return false;
  }
  const card = value as Record<string, unknown>;
  return (
    typeof card.id === "string" &&
    typeof card.title === "string" &&
    typeof card.body === "string" &&
    typeof card.agent_kind === "string" &&
    Array.isArray(card.actions) &&
    card.actions.every((action) => {
      if (!action || typeof action !== "object" || Array.isArray(action)) {
        return false;
      }
      const item = action as Record<string, unknown>;
      return (
        typeof item.id === "string" &&
        typeof item.action === "string" &&
        typeof item.label === "string" &&
        typeof item.tone === "string"
      );
    })
  );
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

function chapterBeats(
  outline: MasterOutlineResponse,
  chapterNumber: number | null,
) {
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

      const rawTarget = textField(relationship, [
        "target",
        "target_id",
        "character_id",
        "name",
      ]);
      if (!rawTarget) {
        return null;
      }

      return {
        target: characterNameById.get(rawTarget) ?? rawTarget,
        type: textField(relationship, ["type", "relation", "kind"]),
        description: textField(relationship, [
          "description",
          "notes",
          "summary",
          "evidence",
        ]),
      };
    })
    .filter((relationship): relationship is WorkbenchCharacterRelationship =>
      Boolean(relationship),
    );
}

function charactersForChapter(
  outline: MasterOutlineResponse,
  characters: CharacterResponse[],
  chapterNumber: number | null,
): WorkbenchCharacter[] {
  const characterNameById = new Map(
    characters.map((character) => [character.id, character.name]),
  );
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
      relationships: characterRelationshipsForWorkbench(
        character.relationships,
        characterNameById,
      ),
    }));
}

function buildOutlineTargetOptions(
  outline: MasterOutlineResponse,
): OutlineTargetOption[] {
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
      {
        value: `${arcPath} / chapter_range_start`,
        label: `${arc.title} · 起始章节`,
      },
      {
        value: `${arcPath} / chapter_range_end`,
        label: `${arc.title} · 结束章节`,
      },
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
        {
          value: `${beatPath} / character_refs`,
          label: `${beatLabel} · 人物引用`,
        },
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
  const draft = useEditorStore((state) => state.draft);
  const saveState = useEditorStore((state) => state.saveState);
  const setDraft = useEditorStore((state) => state.setDraft);
  const setCurrentScene = useEditorStore((state) => state.setCurrentScene);
  const markSaved = useEditorStore((state) => state.markSaved);
  const currentNovelId = useSessionStore((state) => state.currentNovelId);
  const currentNovelName = useSessionStore((state) => state.currentNovelName);
  const setCurrentNovel = useSessionStore((state) => state.setCurrentNovel);
  const currentTaskId = useSessionStore((state) => state.currentTaskId);
  const currentJobStep = useSessionStore((state) => state.currentJobStep);
  const sendV2Frame = useSessionStore((state) => state.sendV2Frame);
  const liveGenerationJobId = useSessionStore(
    (state) => state.liveGenerationJobId,
  );
  const liveGenerationOperation = useSessionStore(
    (state) => state.liveGenerationOperation,
  );
  // PERF-09：Editor 不再订阅完整流式正文，只订阅“是否有正文”这一低频布尔值，
  // 逐 token 变化的全文由 StreamingManuscriptPanel 直连 store 消费。
  const hasLiveGeneratedText = useSessionStore(
    (state) => state.liveGeneratedText.length > 0,
  );
  const liveGenerationStatus = useSessionStore(
    (state) => state.liveGenerationStatus,
  );
  const liveGenerationError = useSessionStore(
    (state) => state.liveGenerationError,
  );
  const liveGenerationInterruption = useSessionStore(
    (state) => state.liveGenerationInterruption,
  );
  const streamAnnotations = useSessionStore((state) => state.streamAnnotations);
  const incomingChatMessage = useSessionStore(
    (state) => state.incomingChatMessage,
  );
  const clearIncomingChatMessage = useSessionStore(
    (state) => state.clearIncomingChatMessage,
  );
  const resetLiveGeneration = useSessionStore(
    (state) => state.resetLiveGeneration,
  );
  const revisionHunks = useSessionStore((state) => state.revisionHunks);
  const agentStatuses = useSessionStore((state) => state.agentStatuses);
  const setCurrentPage = useSessionStore((state) => state.setCurrentPage);
  const openCharacterChangeDetail = useSessionStore(
    (state) => state.openCharacterChangeDetail,
  );
  const setCurrentTaskId = useSessionStore((state) => state.setCurrentTaskId);
  const setCurrentJobStep = useSessionStore((state) => state.setCurrentJobStep);
  const recordRevisionHunk = useSessionStore(
    (state) => state.recordRevisionHunk,
  );
  const interventionNotificationVersion = useSessionStore(
    (state) => state.interventionNotificationVersion,
  );
  const [submitError, setSubmitError] = useState<string | null>(null);
  const [draftConflict, setDraftConflict] = useState<LocalizedMessage | null>(
    null,
  );
  const [actionMessage, setActionMessage] = useState<string | null>(null);
  // BIZ-07：章节管理操作进行中标记（新建/发布快照/删除互斥，防重复提交）。
  const [chapterActionPending, setChapterActionPending] = useState<
    "create" | "publish" | "delete" | null
  >(null);
  const [pendingIntervention, setPendingIntervention] =
    useState<ProduceNextChapterResponse["pending_intervention"]>(null);
  const [pendingInterventionCount, setPendingInterventionCount] = useState(0);
  const [interventionModifyDraft, setInterventionModifyDraft] = useState("");
  const [isInterventionModifyOpen, setIsInterventionModifyOpen] =
    useState(false);
  const [planningModifyDraft, setPlanningModifyDraft] = useState("");
  const [planningChapterRangeDraft, setPlanningChapterRangeDraft] =
    useState("");
  const [planningPacingTargetDraft, setPlanningPacingTargetDraft] =
    useState("");
  const [
    planningPlotlineInstructionDraft,
    setPlanningPlotlineInstructionDraft,
  ] = useState("");
  const [isPlanningModifyOpen, setIsPlanningModifyOpen] = useState(false);
  const [chapterRevisionDraft, setChapterRevisionDraft] = useState("");
  const [isChapterRevisionOpen, setIsChapterRevisionOpen] = useState(false);
  const [outlineUpdateDraft, setOutlineUpdateDraft] = useState("");
  const [outlineUpdateTargetDraft, setOutlineUpdateTargetDraft] = useState("");
  const [outlineUpdateStrategyDraft, setOutlineUpdateStrategyDraft] =
    useState("");
  const [outlineUpdateDependencyDraft, setOutlineUpdateDependencyDraft] =
    useState("");
  const [outlineUpdateTargetOptions, setOutlineUpdateTargetOptions] = useState<
    OutlineTargetOption[]
  >([]);
  const [isOutlineUpdateOpen, setIsOutlineUpdateOpen] = useState(false);
  const [falsePositiveDraft, setFalsePositiveDraft] = useState("");
  const [isFalsePositiveOpen, setIsFalsePositiveOpen] = useState(false);
  const [outlineRollbackSnapshotId, setOutlineRollbackSnapshotId] =
    useState("");
  const [isOutlineRollbackOpen, setIsOutlineRollbackOpen] = useState(false);
  const [branchSwitchBranchId, setBranchSwitchBranchId] = useState("");
  const [isBranchSwitchOpen, setIsBranchSwitchOpen] = useState(false);
  const [includeCharacterTraits, setIncludeCharacterTraits] = useState(true);
  const [includeCharacterRelationships, setIncludeCharacterRelationships] =
    useState(true);
  const [selectedCharacterTraits, setSelectedCharacterTraits] = useState<
    string[]
  >([]);
  const [
    selectedCharacterRelationshipTargets,
    setSelectedCharacterRelationshipTargets,
  ] = useState<string[]>([]);
  const [characterConflictResolutions, setCharacterConflictResolutions] =
    useState<Record<string, CharacterConflictResolution>>({});
  const [
    characterFieldConflictResolutions,
    setCharacterFieldConflictResolutions,
  ] = useState<Record<string, CharacterConflictResolution>>({});
  const [isCharacterChangeDetailOpen, setIsCharacterChangeDetailOpen] =
    useState(false);
  const [draftRevision, setDraftRevision] = useState<number | null>(null);
  const [currentChapterId, setCurrentChapterId] = useState<string | null>(null);
  const [chapterPreviewText, setChapterPreviewText] = useState<string | null>(
    null,
  );
  const [chapterAnnotations, setChapterAnnotations] = useState<
    ManuscriptAnnotation[]
  >([]);
  const [defaultWordCountTarget, setDefaultWordCountTarget] = useState(
    DEFAULT_WORD_COUNT_TARGET,
  );
  const [chapterWordCountOverride, setChapterWordCountOverride] =
    useState<WordCountTarget | null>(null);
  const [isExportingChapters, setIsExportingChapters] = useState(false);
  const [writingMode, setWritingMode] = useState<WritingMode>("single");
  const [writingChapterCount, setWritingChapterCount] = useState(3);
  const [resetProjectOpen, setResetProjectOpen] = useState(false);
  const [resetProjectPending, setResetProjectPending] = useState(false);
  const [guidedInterviewStep, setGuidedInterviewStep] =
    useState<GuidedInterviewStep | null>(null);
  const [startChoice, setStartChoice] = useState<NovelStartMode | null>(null);
  const [setupChoice, setSetupChoice] = useState<SetupMode | null>(null);
  const [guidedInterviewDraft, setGuidedInterviewDraft] =
    useState<GuidedInterviewDraft>({});
  const [
    guidedCrossValidationQuickReplies,
    setGuidedCrossValidationQuickReplies,
  ] = useState<AgentQuickReply[] | null>(null);
  const [guidedCrossValidationFinding, setGuidedCrossValidationFinding] =
    useState<CrossEntityFinding | null>(null);
  const [guidedSetupWorldBible, setGuidedSetupWorldBible] =
    useState<WorldBibleResponse | null>(null);
  const [workbenchOutlineNodes, setWorkbenchOutlineNodes] = useState<
    WorkbenchOutlineNode[]
  >([]);
  const [workbenchHooks, setWorkbenchHooks] = useState<WorkbenchHook[]>([]);
  const [workbenchCharacters, setWorkbenchCharacters] = useState<
    WorkbenchCharacter[]
  >([]);
  const [relatedWorldRules, setRelatedWorldRules] = useState<
    RelatedWorldRule[]
  >([]);
  const [workbenchDossier, setWorkbenchDossier] = useState<
    Record<string, unknown>
  >({});
  const [workbenchContext, setWorkbenchContext] = useState<
    Record<string, unknown>
  >({});
  const [workbenchDecisionCards, setWorkbenchDecisionCards] = useState<
    AgentDecisionCard[]
  >([]);
  const [decisionPendingActionId, setDecisionPendingActionId] = useState<
    string | null
  >(null);
  const [workbenchChapterCount, setWorkbenchChapterCount] = useState(0);
  const [workbenchChapters, setWorkbenchChapters] = useState<
    WorkbenchChapter[]
  >([]);
  const [workbenchTotalWords, setWorkbenchTotalWords] = useState(0);
  const [workbenchWorkflowStage, setWorkbenchWorkflowStage] =
    useState("setup_dossier");
  const [latestWorkbenchJob, setLatestWorkbenchJob] =
    useState<WorkbenchJob | null>(null);
  const [legacyWorkbenchReady, setLegacyWorkbenchReady] = useState(false);
  const [legacyChaptersReady, setLegacyChaptersReady] = useState(false);
  const [liveGenerationStartedAtByJob, setLiveGenerationStartedAtByJob] =
    useState<Record<string, number>>({});
  const [agentMessages, setAgentMessages] = useState([
    {
      id: "director-initial",
      role: "Director",
      text: "我会先帮你把新书方向整理成可连载方案。告诉我题材、主角和核心悬念；如果还没确定，我会逐项追问。",
      timestamp: "",
    },
  ]);
  const [serialStartPending, setSerialStartPending] = useState(false);
  // write_series 提交后轮询任务状态；workbenchReloadKey 变化触发快照重载。
  const serialJobPollRef = useRef<{ novelId: string; jobId: string; active: boolean } | null>(
    null,
  );
  const [workbenchReloadKey, setWorkbenchReloadKey] = useState(0);
  const currentChapter = t(currentChapterKey);
  const selectedWorkbenchChapter = workbenchChapters.find(
    (chapter) => chapter.id === currentChapterId,
  );
  const currentChapterTitle = selectedWorkbenchChapter?.title ?? currentChapter;
  // 传给 memo 化 SeriesWorkbench 的派生数组保持稳定引用（PERF-09）。
  const visibleAnnotations = useMemo(
    () => mergeManuscriptAnnotations(chapterAnnotations, streamAnnotations),
    [chapterAnnotations, streamAnnotations],
  );
  const chapterWordCountTarget =
    chapterWordCountOverride ?? defaultWordCountTarget;
  const revisionDiffHunks: RevisionDiffHunk[] = useMemo(
    () =>
      (currentChapterId
        ? revisionHunks.filter((hunk) => hunk.chapterId === currentChapterId)
        : []
      ).map((hunk) => ({
        id: hunk.hunkId,
        before: hunk.before,
        after: hunk.after,
      })),
    [currentChapterId, revisionHunks],
  );
  // agents 兜底数组以 memo 固定引用，避免每次 Editor 渲染都生成新数组打破子树 memo。
  const fallbackWorkbenchAgents = useMemo(
    () => [
      { kind: "Director", status: "idle" },
      {
        kind: "Writer",
        status: liveGenerationStatus === "streaming" ? "working" : "idle",
      },
      { kind: "Auditor", status: "waiting" },
      { kind: "Continuity", status: "waiting" },
    ],
    [liveGenerationStatus],
  );
  const workbenchAgents =
    agentStatuses.length > 0 ? agentStatuses : fallbackWorkbenchAgents;
  // PERF-09：字数统计属于低频展示，这里在 Editor 渲染时机以 getState 快照解析
  // 正文（流式开始/结束等状态翻转都会触发 Editor 重渲染），不建立逐 token 订阅。
  const liveGeneratedTextSnapshot = useSessionStore.getState().liveGeneratedText;
  const manuscriptCharCount = currentChapterId
    ? countCharacters(
        liveGeneratedTextSnapshot || chapterPreviewText || draft,
      )
    : 0;
  // 大型事件回调经 ref 转发保持稳定引用：依赖的真实状态在其闭包内如实获取，
  // 避免为满足依赖数组而逐层 useCallback 的传递爆炸（PERF-09）。
  const handleSendAgentMessageRef = useRef(handleSendAgentMessage);
  const handleStartChoiceSelectRef = useRef(handleStartChoiceSelect);
  const handleSetupChoiceSelectRef = useRef(handleSetupChoiceSelect);
  const handleDecisionActionRef = useRef(handleDecisionAction);
  const handleRevisionHunkRef = useRef(handleRevisionHunk);
  const handleCreateChapterRef = useRef(handleCreateChapter);
  const handlePublishChapterSnapshotRef = useRef(handlePublishChapterSnapshot);
  const handleDeleteChapterRef = useRef(handleDeleteChapter);
  useEffect(() => {
    handleSendAgentMessageRef.current = handleSendAgentMessage;
    handleStartChoiceSelectRef.current = handleStartChoiceSelect;
    handleSetupChoiceSelectRef.current = handleSetupChoiceSelect;
    handleDecisionActionRef.current = handleDecisionAction;
    handleRevisionHunkRef.current = handleRevisionHunk;
    handleCreateChapterRef.current = handleCreateChapter;
    handlePublishChapterSnapshotRef.current = handlePublishChapterSnapshot;
    handleDeleteChapterRef.current = handleDeleteChapter;
  });
  const sendMessageToAgent = useCallback((payload: SendAgentMessagePayload) => {
    handleSendAgentMessageRef.current(payload);
  }, []);
  const selectStartChoice = useCallback((choice: NovelStartMode) => {
    void handleStartChoiceSelectRef.current(choice);
  }, []);
  const selectSetupChoice = useCallback((choice: SetupMode) => {
    void handleSetupChoiceSelectRef.current(choice);
  }, []);
  const decideWorkbenchAction = useCallback(
    (cardId: string, actionId: string, action: string) => {
      void handleDecisionActionRef.current(cardId, actionId, action);
    },
    [],
  );
  const acceptRevisionHunk = useCallback(
    (hunkId: string, afterOverride?: string) => {
      void handleRevisionHunkRef.current(hunkId, "accept", afterOverride);
    },
    [],
  );
  const revertRevisionHunk = useCallback((hunkId: string) => {
    void handleRevisionHunkRef.current(hunkId, "revert");
  }, []);
  // BIZ-07：章节管理回调同样经 ref 转发，保持传给 memo 化 SeriesWorkbench 的
  // props 引用稳定，避免内联箭头函数打破子树 memo（PERF-09）。
  const createChapter = useCallback(() => {
    void handleCreateChapterRef.current();
  }, []);
  const publishChapterSnapshot = useCallback((chapterId: string) => {
    void handlePublishChapterSnapshotRef.current(chapterId);
  }, []);
  const deleteChapter = useCallback((chapterId: string) => {
    void handleDeleteChapterRef.current(chapterId);
  }, []);
  const selectWorkbenchChapter = useCallback(
    (chapterId: string) => {
      const selected = workbenchChapters.find(
        (item) => item.id === chapterId,
      );
      setCurrentChapterId(chapterId);
      setChapterPreviewText(selected?.content ?? "");
      // 切章时清空上一章的流式正文，并只接受新章节的流式 token。
      resetLiveGeneration(null, chapterId);
    },
    [resetLiveGeneration, workbenchChapters],
  );
  const updateWorkbenchWordCountTarget = useCallback(
    async (chapterId: string, target: { min: number; max: number }) => {
      setChapterWordCountOverride(target);
      if (currentNovelId) {
        await updateNovelChapter(currentNovelId, chapterId, {
          length_target_min: target.min,
          length_target_max: target.max,
        });
      }
    },
    [currentNovelId],
  );
  const handleWorkbenchTabChange = useCallback(
    (tab: "dossier" | "chapter" | "writing" | "revision") => {
      if (tab === "writing") {
        setAgentMessages((messages) =>
          messages.filter(
            (message) =>
              message.id !== "director-initial" &&
              !isReadinessMessage(message),
          ),
        );
      }
    },
    [],
  );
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
  const pendingInterventionConflictGroups = groupCharacterConflicts(
    pendingInterventionConflicts,
  );
  useEffect(() => {
    let active = true;

    async function loadNovelWordCountTarget() {
      if (!currentNovelId) {
        setDefaultWordCountTarget(DEFAULT_WORD_COUNT_TARGET);
        return;
      }

      setDefaultWordCountTarget(DEFAULT_WORD_COUNT_TARGET);

      if (!currentChapterId) {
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
        }
      } catch {
        // A failed settings request must not borrow the previous project's target.
      }
    }

    void loadNovelWordCountTarget();

    return () => {
      active = false;
    };
  }, [currentChapterId, currentNovelId]);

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
      pendingCharacterChangeDetail.relationships.map(
        (relationship) => relationship.target,
      ),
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
    // PERF-09：完成态只在 status 翻转时执行一次，这里以 getState 快照取定稿全文，
    // 不为字数统计建立逐 token 的全文订阅。
    const wordCount = countManuscriptWords(
      useSessionStore.getState().liveGeneratedText,
    );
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
          timestamp: new Intl.DateTimeFormat(
            language === "zh" ? "zh-CN" : "en-US",
            {
              hour: "2-digit",
              minute: "2-digit",
              hour12: false,
            },
          ).format(new Date(completedAt)),
        },
      ];
    });
  }, [
    language,
    liveGenerationJobId,
    liveGenerationOperation,
    liveGenerationStartedAtByJob,
    liveGenerationStatus,
  ]);

  useEffect(() => {
    let active = true;

    async function loadGuidedSetupDraft() {
      if (!currentNovelId || !currentChapterId) {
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
        const timestamp = new Intl.DateTimeFormat(
          language === "zh" ? "zh-CN" : "en-US",
          {
            hour: "2-digit",
            minute: "2-digit",
            hour12: false,
          },
        ).format(new Date());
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
        .filter(
          (annotation) =>
            !existingIds.has(`annotation-report-${annotation.id}`),
        )
        .map((annotation) => ({
          id: `annotation-report-${annotation.id}`,
          role: annotation.agent,
          text: annotation.suggestion
            ? `${annotation.message}\n建议：${annotation.suggestion}`
            : annotation.message,
          timestamp: new Intl.DateTimeFormat(
            language === "zh" ? "zh-CN" : "en-US",
            {
              hour: "2-digit",
              minute: "2-digit",
              hour12: false,
            },
          ).format(new Date()),
        }));

      return annotationMessages.length > 0
        ? [...messages, ...annotationMessages]
        : messages;
    });
  }, [language, streamAnnotations]);

  useEffect(() => {
    let active = true;

    async function loadDraft() {
      if (!currentNovelId || !currentChapterId) {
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
  }, [currentChapterId, currentNovelId, currentSceneId, markSaved, setDraft]);

  useEffect(() => {
    let active = true;

    async function loadWorkbenchSnapshot() {
      if (!currentNovelId) {
        return;
      }

      try {
        let snapshot;
        try {
          snapshot = await getLegacyWorkbenchSnapshot(currentNovelId);
        } catch {
          snapshot = await getWorkbenchSnapshot(currentNovelId);
        }
        if (!active) {
          return;
        }

        // PERF-13：快照先决定 legacyWorkbenchReady，其余初始化请求互不依赖，
        // 并行拉取；单个失败不再静默，聚合后统一提示一次。
        const [
          contextOverviewResult,
          agentFlowResult,
          contextDetailsResult,
          charactersResult,
          plotlinesResult,
          readinessResult,
        ] = await Promise.allSettled([
          getLegacyContextOverview(currentNovelId),
          getLegacyAgentFlow(currentNovelId),
          getLegacyContextDetails(currentNovelId),
          listLegacyCharacters(currentNovelId),
          listLegacyPlotlines(currentNovelId),
          getCreationReadiness(),
        ]);

        if (!active) {
          return;
        }

        const failedLabels: string[] = [];
        if (contextOverviewResult.status === "rejected") failedLabels.push("上下文概览");
        if (agentFlowResult.status === "rejected") failedLabels.push("Agent 流程");
        if (contextDetailsResult.status === "rejected") failedLabels.push("上下文详情");
        if (charactersResult.status === "rejected") failedLabels.push("人物库");
        if (plotlinesResult.status === "rejected") failedLabels.push("情节线");
        if (readinessResult.status === "rejected") failedLabels.push("创作就绪状态");
        if (failedLabels.length > 0) {
          setActionMessage(
            `部分工作台数据加载失败（${failedLabels.join("、")}），其余功能不受影响，可稍后重试。`,
          );
        }

        const readiness =
          readinessResult.status === "fulfilled" ? readinessResult.value : undefined;
        if (snapshot.title) {
          setCurrentNovel(currentNovelId, snapshot.title);
        }
        setLegacyWorkbenchReady(true);

        setAgentMessages(
          snapshot.messages.length > 0
            ? snapshot.messages.map((message) => ({
                id: message.id,
                role: message.role,
                text: message.content,
                quickReplies: message.quick_replies,
                questions: message.questions,
                timestamp: new Intl.DateTimeFormat(
                  language === "zh" ? "zh-CN" : "en-US",
                  {
                    hour: "2-digit",
                    minute: "2-digit",
                    hour12: false,
                  },
                ).format(new Date(message.created_at)),
              }))
            : [
                {
                  id: "director-initial",
                  role: "Director",
                  text: "我会先帮你把新书方向整理成可连载方案。告诉我题材、主角和核心悬念；如果还没确定，我会逐项追问。",
                  timestamp: "",
                },
              ],
        );
        const infrastructureWarnings = getCreationReadinessMessages(
          readiness ?? {},
        );
        if (infrastructureWarnings.length > 0 && active) {
          setAgentMessages((messages) => {
            if (messages.some(isReadinessMessage)) return messages;
            return [
              ...messages,
              {
                id: "opening-capability-degraded",
                role: "Director",
                text: `我检测到创作能力处于降级状态：${infrastructureWarnings.join("；")}。`,
                timestamp: "",
              },
              {
                id: "opening-capability-degraded-details",
                role: "Director",
                text: readinessImpactText(readiness ?? {}),
                timestamp: "",
              },
              {
                id: "opening-capability-degraded-safe",
                role: "Director",
                text: "未列出的创作能力仍可正常使用。",
                timestamp: "",
              },
            ];
          });
        }

        const chapter = snapshot.chapters[0] ?? null;
        setWorkbenchChapters(
          snapshot.chapters.map((item) => ({
            id: item.id,
            index: item.number,
            title: item.title,
            status: item.status,
            content: item.content,
          })),
        );
        setWorkbenchChapterCount(snapshot.chapters.length);
        setWorkbenchTotalWords(
          snapshot.chapters.reduce(
            (total, item) => total + (item.content?.length ?? 0),
            0,
          ),
        );
        setWorkbenchWorkflowStage(snapshot.phase);
        setLatestWorkbenchJob(
          snapshot.job
            ? {
                id: snapshot.job.id,
                status: snapshot.job.status,
                context: { idempotency_key: snapshot.job.idempotency_key },
              }
            : null,
        );
        if (chapter) {
          setCurrentChapterId(chapter.id);
          // 契约中 content 可缺省（Option），与 selected?.content ?? "" 的处理一致。
          setChapterPreviewText(chapter.content ?? "");
          setWorkbenchOutlineNodes(
            snapshot.chapters.map((item) => ({
              id: item.id,
              title: item.title,
              status: item.status,
            })),
          );
        } else {
          setCurrentChapterId(null);
          setChapterPreviewText(null);
          setChapterAnnotations([]);
          setChapterWordCountOverride(null);
          setWorkbenchOutlineNodes([]);
        }
        setWorkbenchCharacters(
          workbenchCharactersFromSnapshot(snapshot.context.characters),
        );
        setWorkbenchHooks(
          workbenchHooksFromSnapshot(snapshot.context.plotlines),
        );
        setRelatedWorldRules(
          worldRulesFromSnapshot(snapshot.context.world_rules),
        );
        setWorkbenchDossier(snapshot.dossier);
        setWorkbenchContext(snapshot.context);
        setWorkbenchDecisionCards(snapshot.decision_cards);

        setCurrentTaskId(
          snapshot.job && !isTerminalJobStatus(snapshot.job.status)
            ? snapshot.job.id
            : null,
        );
        setCurrentJobStep(
          snapshot.job ? `${snapshot.job.kind}:${snapshot.job.status}` : null,
        );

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
        // 快照不可用时清空跨项目镜像数据，避免上一本书的内容污染当前视图。
        if (active) {
          setLegacyWorkbenchReady(false);
          setAgentMessages([]);
          setWorkbenchDecisionCards([]);
          resetLiveGeneration(null);
          setCurrentTaskId(null);
          setSubmitError(t("editor.workbenchSnapshotUnavailable"));
        }
      }
    }

    void loadWorkbenchSnapshot();
    return () => {
      active = false;
      setLegacyWorkbenchReady(false);
      setLegacyChaptersReady(false);
    };
  }, [
    currentNovelId,
    language,
    recordRevisionHunk,
    resetLiveGeneration,
    setCurrentNovel,
    setCurrentJobStep,
    setCurrentTaskId,
    workbenchReloadKey,
  ]);

  // 实时通道下发的聊天回执（如返修排队确认）合并进群聊记录，消费即清避免重放。
  useEffect(() => {
    if (!incomingChatMessage) {
      return;
    }
    const { id, text, command } = incomingChatMessage;
    setAgentMessages((messages) => {
      if (messages.some((message) => message.id === id)) {
        return messages;
      }
      return [
        ...messages,
        {
          id,
          role: command ? "Director" : "system",
          text,
          timestamp: "",
        },
      ];
    });
    clearIncomingChatMessage();
  }, [clearIncomingChatMessage, incomingChatMessage]);

  useEffect(() => {
    let active = true;

    async function loadChapterPreview() {
      if (!currentNovelId || !legacyWorkbenchReady) {
        setCurrentChapterId(null);
        setChapterPreviewText(null);
        setChapterAnnotations([]);
        setChapterWordCountOverride(null);
        setWorkbenchOutlineNodes([]);
        setWorkbenchHooks([]);
        setWorkbenchCharacters([]);
        setRelatedWorldRules([]);
        setWorkbenchDossier({});
        setWorkbenchContext({});
        return;
      }

      try {
        let response;
        try {
          response = await listLegacyChapters(currentNovelId);
        } catch {
          response = await listChapters(currentNovelId);
        }
        const chapter = response.chapters[0] ?? null;
        const chapterNumber = chapter?.chapter_number ?? null;
        const nextAnnotations =
          chapter?.annotations
            .filter((annotation) => !annotation.resolved)
            .map(manuscriptAnnotationFromChapter) ?? [];

        if (active) {
          setWorkbenchChapterCount(response.chapters.length);
          setWorkbenchTotalWords(
            response.chapters.reduce(
              (total, item) => total + (item.word_count ?? item.content.length),
              0,
            ),
          );
          setCurrentChapterId(chapter?.chapter_id ?? null);
          setChapterPreviewText(chapter?.content || chapter?.draft || null);
          setChapterAnnotations(nextAnnotations);
          setChapterWordCountOverride(
            chapter &&
              (chapter.length_target_min !== null ||
                chapter.length_target_max !== null)
              ? {
                  min: chapter.length_target_min ?? defaultWordCountTarget.min,
                  max: chapter.length_target_max ?? defaultWordCountTarget.max,
                }
              : null,
          );
          setAgentMessages((messages) => {
            const existingIds = new Set(messages.map((message) => message.id));
            const annotationMessages = nextAnnotations
              .filter(
                (annotation) =>
                  !existingIds.has(`annotation-report-${annotation.id}`),
              )
              .map((annotation) => ({
                id: `annotation-report-${annotation.id}`,
                role: annotation.agent,
                text: annotation.suggestion
                  ? `${annotation.message}\n建议：${annotation.suggestion}`
                  : annotation.message,
                timestamp: new Intl.DateTimeFormat(
                  language === "zh" ? "zh-CN" : "en-US",
                  {
                    hour: "2-digit",
                    minute: "2-digit",
                    hour12: false,
                  },
                ).format(new Date()),
              }));

            return annotationMessages.length > 0
              ? [...messages, ...annotationMessages]
              : messages;
          });
          setLegacyChaptersReady(true);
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
          setWorkbenchChapterCount(0);
          setWorkbenchTotalWords(0);
          setLatestWorkbenchJob(null);
        }
      }
    }

    void loadChapterPreview();

    return () => {
      active = false;
    };
  }, [currentNovelId, defaultWordCountTarget, language, legacyWorkbenchReady]);

  useEffect(() => {
    let active = true;

    async function loadPendingInterventions() {
      if (!currentNovelId || !legacyChaptersReady) {
        setPendingInterventionCount(0);
        return;
      }

      try {
        const response = await getLegacyRuntimeActivity(currentNovelId, 1, 20);
        if (active) {
          const pending = response.pending_interventions_total;
          setPendingInterventionCount(
            typeof pending === "number" ? pending : 0,
          );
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
  }, [currentNovelId, interventionNotificationVersion, legacyChaptersReady]);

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

    // BIZ-10：自动保存竞态防护。请求以发起时的场景 id（闭包捕获）发出；
    // 响应回来时若用户已切换到其他场景，则整包丢弃——不写 base_revision、
    // 不更新 draftRevision/markSaved/draftConflict，避免旧场景的保存结果
    // 污染新场景的编辑状态。同场景内的在途请求行为保持不变。
    const sceneIdAtSaveStart = currentSceneId;

    function sceneChangedMidSave(): boolean {
      return useEditorStore.getState().currentSceneId !== sceneIdAtSaveStart;
    }

    const timeout = window.setTimeout(() => {
      void (async () => {
        try {
          const saved = await saveSceneDraft(currentNovelId, sceneIdAtSaveStart, {
            base_revision: draftRevision,
            draft_text: draft,
          });

          if (sceneChangedMidSave()) {
            return;
          }
          setDraftConflict(null);
          setDraftRevision(saved.revision);
          markSaved();
        } catch (error) {
          if (sceneChangedMidSave()) {
            return;
          }
          setDraftConflict(
            error instanceof Error && error.message.includes("409")
              ? { key: "editor.draftChangedElsewhere" }
              : { key: "editor.autosaveUnavailable" },
          );
        }
      })();
    }, 800);

    return () => window.clearTimeout(timeout);
  }, [
    currentNovelId,
    currentSceneId,
    draft,
    draftRevision,
    markSaved,
    saveState,
  ]);

  async function handleExportChapters(chapters: WorkbenchChapter[]) {
    if (!chapters.length) {
      setSubmitError("暂无可导出的章节。");
      return;
    }
    setIsExportingChapters(true);
    try {
      const content = chapters
        .map(
          (chapter) =>
            `# ${chapter.title}\n\n${(chapter.content ?? "").trimEnd()}\n`,
        )
        .join("\n");
      const blob = new Blob([content], { type: "text/markdown;charset=utf-8" });
      const url = URL.createObjectURL(blob);
      const link = document.createElement("a");
      link.href = url;
      link.download = `${currentNovelName.trim() || "novel"}.md`;
      document.body.appendChild(link);
      link.click();
      link.remove();
      URL.revokeObjectURL(url);
      setActionMessage("章节已导出。");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "导出失败。");
    } finally {
      setIsExportingChapters(false);
    }
  }

  // BIZ-07：新建章节。成功后并入工作台章节列表并切换到新章。
  async function handleCreateChapter() {
    if (!currentNovelId || chapterActionPending) {
      return;
    }
    setChapterActionPending("create");
    try {
      const nextNumber = workbenchChapters.length + 1;
      const chapter = await createNovelChapter(currentNovelId, {
        title: t("editor.newChapterDefaultTitle", { number: nextNumber }),
      });
      const created: WorkbenchChapter = {
        id: chapter.chapter_id,
        index: chapter.chapter_number,
        title: chapter.title,
        status: chapter.status,
        content: chapter.content ?? "",
      };
      setWorkbenchChapters((chapters) => [...chapters, created]);
      setWorkbenchChapterCount((count) => count + 1);
      setCurrentChapterId(created.id);
      setChapterPreviewText("");
      // 切到新章时清空上一章的流式正文（同 selectWorkbenchChapter），
      // 防止旧章节的流式内容串入新章节视图。
      resetLiveGeneration(null, created.id);
      setActionMessage(
        t("editor.chapterCreated", { number: chapter.chapter_number }),
      );
    } catch (error) {
      setSubmitError(
        error instanceof Error
          ? error.message
          : t("editor.chapterCreateFailed"),
      );
    } finally {
      setChapterActionPending(null);
    }
  }

  // BIZ-07：发布当前章节快照（pre/post 双快照由后端在发布事务中生成）。
  async function handlePublishChapterSnapshot(chapterId: string) {
    if (!currentNovelId || chapterActionPending) {
      return;
    }
    const chapter = workbenchChapters.find(
      (item) => item.id === chapterId,
    );
    setChapterActionPending("publish");
    try {
      const published = await publishNovelChapter(currentNovelId, chapterId);
      setWorkbenchChapters((chapters) =>
        chapters.map((item) =>
          item.id === chapterId
            ? {
                ...item,
                status: published.status,
                content: published.content ?? item.content ?? "",
              }
            : item,
        ),
      );
      if (chapterId === currentChapterId) {
        setChapterPreviewText(published.content ?? chapterPreviewText);
      }
      setActionMessage(
        t("editor.chapterSnapshotPublished", {
          number: published.chapter_number,
        }),
      );
    } catch (error) {
      setSubmitError(
        error instanceof Error
          ? error.message
          : t("editor.chapterSnapshotPublishFailed"),
      );
    } finally {
      setChapterActionPending(null);
    }
  }

  // BIZ-07：删除章节（硬删除，后端同事务清理快照/偏差等子表）。
  // 当前章节被删时切到剩余首章，避免正文面板悬空。
  async function handleDeleteChapter(chapterId: string) {
    if (!currentNovelId || chapterActionPending) {
      return;
    }
    const chapter = workbenchChapters.find((item) => item.id === chapterId);
    if (!chapter) {
      return;
    }
    const confirmed = window.confirm(
      t("editor.deleteChapterConfirm", {
        number: chapter.index ?? 0,
        title: chapter.title,
      }),
    );
    if (!confirmed) {
      return;
    }

    setChapterActionPending("delete");
    try {
      await deleteNovelChapter(currentNovelId, chapterId);
      const remaining = workbenchChapters.filter(
        (item) => item.id !== chapterId,
      );
      setWorkbenchChapters(remaining);
      setWorkbenchChapterCount(remaining.length);
      if (chapterId === currentChapterId) {
        const fallback = remaining[0] ?? null;
        setCurrentChapterId(fallback?.id ?? null);
        setChapterPreviewText(fallback?.content ?? null);
        // 当前章被删除后立即清空其流式状态，防止已删章节的流式正文
        // 串入剩余章节视图（章节已不存在，后续帧也不应再写入）。
        resetLiveGeneration(null, fallback?.id ?? null);
      }
      setActionMessage(
        t("editor.chapterDeleted", { number: chapter.index ?? 0 }),
      );
    } catch (error) {
      setSubmitError(
        error instanceof Error
          ? error.message
          : t("editor.chapterDeleteFailed"),
      );
    } finally {
      setChapterActionPending(null);
    }
  }

  async function handleRequestSerialStart() {
    if (!currentNovelId) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }
    if (serialStartPending) {
      return;
    }

    const chapterCount = writingMode === "multi" ? writingChapterCount : 1;
    setSerialStartPending(true);
    try {
      const result = await writeLegacyNovelSeries(currentNovelId, {
        idempotency_key:
          globalThis.crypto?.randomUUID?.() ?? `write-series-${Date.now()}`,
        start_chapter_index: 1,
        chapter_count: chapterCount,
        title_prefix: "第",
        goal:
          draft.trim() ||
          "保持人物动机、世界规则和剧情线连续，完成当前写作闭环。",
      });
      setCurrentTaskId(result.job.id);
      setCurrentJobStep(`write_series:${result.status}`);
      setActionMessage("连续写作任务已排队。");
      startSerialJobPolling(currentNovelId, result.job.id);
    } catch (error) {
      setSubmitError(
        error instanceof Error ? error.message : "无法启动连续写作任务。",
      );
    } finally {
      setSerialStartPending(false);
    }
  }

  function startSerialJobPolling(novelId: string, jobId: string) {
    serialJobPollRef.current = { novelId, jobId, active: true };
    void pollSerialJob(novelId, jobId);
  }

  async function pollSerialJob(novelId: string, jobId: string) {
    const poll = serialJobPollRef.current;
    while (poll?.active && serialJobPollRef.current === poll) {
      await new Promise((resolve) => setTimeout(resolve, 2000));
      if (!poll.active || serialJobPollRef.current !== poll) {
        return;
      }
      let job;
      try {
        job = await getLegacyNovelJob(novelId, jobId);
      } catch {
        // 服务暂不可达时继续下一轮轮询；不中断进行中的写作任务。
        continue;
      }
      setCurrentJobStep(`write_series:${job.status}`);
      if (job.status === "succeeded") {
        poll.active = false;
        setCurrentTaskId(null);
        setActionMessage("连续写作已完成，工作台已刷新。");
        setWorkbenchReloadKey((key) => key + 1);
        return;
      }
      if (job.status === "failed" || job.status === "cancelled") {
        poll.active = false;
        setCurrentTaskId(null);
        setSubmitError(
          job.status === "failed"
            ? `连续写作任务失败：${job.error ?? "请查看任务详情。"}`
            : "连续写作任务已取消。",
        );
        return;
      }
    }
  }

  useEffect(() => {
    return () => {
      if (serialJobPollRef.current) {
        serialJobPollRef.current.active = false;
      }
    };
  }, []);

  async function handleCancelSerialWriting() {
    if (!currentNovelId || !currentTaskId) {
      return;
    }
    try {
      const job = await cancelLegacyNovelJob(currentNovelId, currentTaskId);
      setCurrentJobStep(`write_series:${job.status}`);
      setActionMessage("连续写作任务已取消。");
      setCurrentTaskId(null);
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "取消写作失败。");
    }
  }

  async function handleResetProject() {
    if (!currentNovelId) {
      return;
    }
    setResetProjectPending(true);
    try {
      await resetLegacyNovelProject(currentNovelId);
      setResetProjectOpen(false);
      setCurrentTaskId(null);
      setCurrentJobStep(null);
      setChapterPreviewText(null);
      setChapterAnnotations([]);
      setWorkbenchOutlineNodes([]);
      setWorkbenchHooks([]);
      setWorkbenchCharacters([]);
      setRelatedWorldRules([]);
      setWorkbenchDecisionCards([]);
      setAgentMessages([]);
      // 重置后清空工作台章节镜像与流式状态，并 bump reload key 触发快照重载，
      // 让 UI 与服务端已清空的数据对齐（旧章节列表/字数不得残留）。
      setWorkbenchChapters([]);
      setWorkbenchChapterCount(0);
      setWorkbenchTotalWords(0);
      setCurrentChapterId(null);
      resetLiveGeneration(null);
      setWorkbenchReloadKey((key) => key + 1);
      setActionMessage("项目已清空，可以重新开始。");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "项目重置失败。");
    } finally {
      setResetProjectPending(false);
    }
  }

  async function handleProduceNextChapterPlan() {
    if (!currentNovelId) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }
    if (serialStartPending) {
      return;
    }

    setSerialStartPending(true);
    try {
      const plan = await produceNextChapterPlan(currentNovelId, {
        human_intervention_required: false,
      });
      const planStages = formatPlanStages(plan.stages);
      setPendingIntervention(plan.pending_intervention ?? null);
      setIsInterventionModifyOpen(false);
      setInterventionModifyDraft("");
      setAgentMessages((messages) => {
        const message = {
          id: "outliner-summary",
          role: "Outliner",
          text: `场景大纲已生成。\n场景数：${plan.stages.length}\n大纲要点：${planStages}`,
          timestamp: new Intl.DateTimeFormat(
            language === "zh" ? "zh-CN" : "en-US",
            {
              hour: "2-digit",
              minute: "2-digit",
              hour12: false,
            },
          ).format(new Date()),
        };
        return messages.some((existing) => existing.id === message.id)
          ? messages.map((existing) =>
              existing.id === message.id ? message : existing,
            )
          : [...messages, message];
      });
      setActionMessage(
        plan.pending_intervention ? null : `下一章流程：${planStages}`,
      );
    } catch (error) {
      setSubmitError(
        error instanceof Error
          ? error.message
          : t("editor.startJobUnavailable"),
      );
    } finally {
      setSerialStartPending(false);
    }
  }

  async function handleResolveIntervention(
    decision: string,
    decisionNote?: string,
  ) {
    if (!currentNovelId || !pendingIntervention?.id) {
      setSubmitError(t("editor.selectNovelFirst"));
      return;
    }

    try {
      const result = await resolveIntervention(
        currentNovelId,
        pendingIntervention.id,
        {
          decision,
          decision_note: decisionNote,
        },
      );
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
      setSubmitError(
        error instanceof Error
          ? error.message
          : t("editor.startJobUnavailable"),
      );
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

    if (
      action === "revise_chapter" &&
      pendingIntervention?.point === "deviation_review"
    ) {
      setIsChapterRevisionOpen(true);
      setIsInterventionModifyOpen(false);
      setIsPlanningModifyOpen(false);
      setIsOutlineUpdateOpen(false);
      setIsFalsePositiveOpen(false);
      setIsOutlineRollbackOpen(false);
      setIsBranchSwitchOpen(false);
      return;
    }

    if (
      action === "update_outline" &&
      pendingIntervention?.point === "deviation_review"
    ) {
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

    if (
      action === "restore_snapshot" &&
      pendingIntervention?.point === "outline_rollback"
    ) {
      setIsOutlineRollbackOpen(true);
      setIsChapterRevisionOpen(false);
      setIsOutlineUpdateOpen(false);
      setIsFalsePositiveOpen(false);
      setIsInterventionModifyOpen(false);
      setIsPlanningModifyOpen(false);
      setIsBranchSwitchOpen(false);
      return;
    }

    if (
      action === "switch_branch" &&
      pendingIntervention?.point === "branch_switch"
    ) {
      setIsBranchSwitchOpen(true);
      setIsChapterRevisionOpen(false);
      setIsOutlineUpdateOpen(false);
      setIsFalsePositiveOpen(false);
      setIsOutlineRollbackOpen(false);
      setIsInterventionModifyOpen(false);
      setIsPlanningModifyOpen(false);
      return;
    }

    if (
      action === "approve" &&
      pendingIntervention?.point === "character_change"
    ) {
      const conflictResolutions = pendingInterventionConflictGroups.flatMap(
        (group) => {
          const resolution = characterConflictResolutions[group.category];
          return resolution ? [{ category: group.category, resolution }] : [];
        },
      );
      const fieldConflictResolutions =
        pendingCharacterChangeDetail.fieldConflicts.flatMap((conflict) => {
          const resolution =
            characterFieldConflictResolutions[
              characterFieldConflictKey(conflict)
            ];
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
        });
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
    void handleResolveIntervention(
      "update_outline",
      JSON.stringify(decisionNote),
    );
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

  function toggleSelectedCharacterRelationship(
    target: string,
    checked: boolean,
  ) {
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
    const timestamp = new Intl.DateTimeFormat(
      language === "zh" ? "zh-CN" : "en-US",
      {
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      },
    ).format(new Date());

    // 记录本次发送的乐观回执 id：响应返回后只移除这一条，
    // 历史消息中同文本的 User 发言不得被误删。
    const optimisticMessageId = createOptimisticMessageId("user");
    setAgentMessages((messages) => [
      ...messages,
      {
        id: optimisticMessageId,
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
    } else if (
      guidedCrossValidationQuickReplies &&
      payload.text.includes("后续再处理")
    ) {
      void deferGuidedCrossValidationFinding(timestamp);
    } else if (currentNovelId) {
      void sendLegacyAgentMessage(currentNovelId, {
        message: payload.text,
        setup_mode: "focused",
        decision_mode: "key_moments",
        // The reference workbench persists both sides of the conversation so a
        // refresh restores the complete thread, not only the Director reply.
        record_user_message: true,
      })
        .then((response) => {
          const nextMessages = response.agent_messages.map((message) => ({
            id: message.id,
            role: message.role === "user" ? "User" : "Director",
            text: message.body,
            quickReplies: message.quickReplies,
            questions: message.questions,
            timestamp: message.timestamp ?? timestamp,
          }));
          setAgentMessages((messages) => {
            const localMessages = messages.filter(
              (message) =>
                !response.agent_messages.some(
                  (item) => item.id === message.id,
                ) && message.id !== optimisticMessageId,
            );
            return [...localMessages, ...nextMessages];
          });
        })
        .catch((error) => {
          setSubmitError(
            error instanceof Error ? error.message : "Director 暂时不可用。",
          );
        });
    }
  }

  async function handleDecisionAction(
    cardId: string,
    actionId: string,
    action: string,
  ) {
    if (!currentNovelId) {
      return;
    }
    try {
      setDecisionPendingActionId(actionId);
      setSubmitError(null);
      const response = await submitLegacyDecisionAction(currentNovelId, {
        card_id: cardId,
        action_id: actionId,
        action,
      });
      setWorkbenchDecisionCards(
        response.decision_cards.filter(isAgentDecisionCard),
      );
      setAgentMessages(
        response.agent_messages.map((message) => ({
          id: message.id,
          role: message.role === "user" ? "User" : "Director",
          text: message.body,
          quickReplies: message.quickReplies,
          questions: message.questions,
          timestamp: message.timestamp ?? new Date().toISOString(),
        })),
      );
      setActionMessage("已提交选择，Director 会继续推进下一步。");
    } catch (error) {
      setSubmitError(error instanceof Error ? error.message : "决策提交失败。");
    } finally {
      setDecisionPendingActionId(null);
    }
  }

  async function handleStartChoiceSelect(choice: NovelStartMode) {
    const timestamp = new Intl.DateTimeFormat(
      language === "zh" ? "zh-CN" : "en-US",
      {
        hour: "2-digit",
        minute: "2-digit",
        hour12: false,
      },
    ).format(new Date());

    if (choice === "from_scratch") {
      setSetupChoice(null);
      setStartChoice(choice);
      // 就绪状态只在有项目上下文时拉取；拉取失败才提示无法确认，健康时不输出
      // 任何降级话术，有 warnings 时按列表展示（对齐 loadWorkbenchSnapshot 模式），
      // 不得在就绪状态未知/健康时硬编码虚假降级信息。
      let readiness: CreationReadiness = {};
      let readinessUnavailable = false;
      if (currentNovelId) {
        try {
          readiness = await getCreationReadiness();
        } catch {
          readinessUnavailable = true;
        }
      }
      const infrastructureWarnings = getCreationReadinessMessages(readiness);
      const degradedMessages: Array<{
        id: string;
        role: string;
        text: string;
        timestamp: string;
      }> = readinessUnavailable
        ? [
            {
              id: "opening-capability-degraded",
              role: "Director",
              text: t("editor.readinessUnavailable"),
              timestamp: "",
            },
          ]
        : infrastructureWarnings.length > 0
          ? [
              {
                id: "opening-capability-degraded",
                role: "Director",
                text: `我检测到创作能力处于降级状态：${infrastructureWarnings.join("；")}。`,
                timestamp: "",
              },
              {
                id: "opening-capability-degraded-details",
                role: "Director",
                text: readinessImpactText(readiness),
                timestamp: "",
              },
              {
                id: "opening-capability-degraded-safe",
                role: "Director",
                text: "未列出的创作能力仍可正常使用。",
                timestamp: "",
              },
            ]
          : [];
      setAgentMessages((messages) => [
        ...(messages.some(isReadinessMessage)
          ? messages
          : [...messages, ...degradedMessages]),
        {
          id: "opening-start-choice-user-from_scratch",
          role: "User",
          text: "从零开书",
          timestamp: "",
        },
        {
          id: "opening-start-choice-agent-from_scratch",
          role: "Director",
          text: "好，我们先确定沟通节奏。你想先抓重点，还是把设定拆细聊清楚？",
          timestamp: "",
        },
      ]);
      if (currentNovelId) {
        try {
          await updateLegacyWritingFlow(currentNovelId, {
            workflow_stage: "setup_chat",
            start_mode: choice,
          });
          const flow = await getLegacyAgentFlow(currentNovelId);
          if (Array.isArray(flow.agent_messages) && flow.agent_messages.length > 0) {
            setAgentMessages(
              legacyAgentMessagesForEditor(flow.agent_messages as LegacyAgentMessage[]),
            );
          }
        } catch (error) {
          setSubmitError(
            error instanceof Error ? error.message : "开书流程暂时不可用。",
          );
        }
      } else {
        setStartChoice(choice);
      }
      return;
    }

    setStartChoice(choice);
    const text =
      choice === "continue_existing"
        ? "基于已有内容继续规划和写作。"
        : "导入设定或章节素材。";
    handleSendAgentMessage({ text, quote: null, command: null });
    setAgentMessages((messages) => [
      ...messages,
      {
        id: `start-choice-${choice}`,
        role: "Director",
        text:
          choice === "continue_existing"
            ? "好的，我会先读取已有正文并继续规划。"
            : "好的，请先提交需要整理的设定、章节或素材。",
        timestamp,
      },
    ]);
  }

  async function handleSetupChoiceSelect(choice: SetupMode) {
    setSetupChoice(choice);
    setGuidedInterviewDraft({});
    setGuidedCrossValidationQuickReplies(null);
    setGuidedCrossValidationFinding(null);
    setGuidedInterviewStep("premise");
    const choiceLabel = choice === "detailed" ? "详细沟通" : "重点沟通";
    const reply =
      choice === "detailed"
        ? "我们逐项拆清楚题材、世界规则、主角、人际关系和剧情线。你可以先从任意一项开始。"
        : "先告诉我题材、主角和核心冲突。你也可以只说一句想法，我会整理成档案。";
    setAgentMessages((messages) => [
      ...messages,
      {
        id: `opening-setup-choice-user-${choice}`,
        role: "User",
        text: choiceLabel,
        timestamp: "",
      },
      {
        id: `opening-setup-choice-agent-${choice}`,
        role: "Director",
        text: reply,
        timestamp: "",
      },
    ]);
    try {
      if (currentNovelId) {
        await updateLegacyWritingFlow(currentNovelId, {
          workflow_stage: "setup_dossier",
          start_mode: "from_scratch",
          setup_mode: choice,
        });
        const flow = await getLegacyAgentFlow(currentNovelId);
        if (Array.isArray(flow.agent_messages) && flow.agent_messages.length > 0) {
          setAgentMessages(
            legacyAgentMessagesForEditor(flow.agent_messages as LegacyAgentMessage[]),
          );
        }
      }
    } catch (error) {
      setSubmitError(
        error instanceof Error ? error.message : "沟通方式暂时无法保存。",
      );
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

  function appendGuidedInterviewPrompt(
    step: GuidedInterviewStep,
    timestamp: string,
  ) {
    const promptByStep: Record<GuidedInterviewStep, string> = {
      premise:
        "主题一：前提与结局\n欢迎！让我们先建立故事的核心骨架。这个故事讲的是什么？用一句话描述。也可以先选一个快捷预设，再补充你自己的细节。",
      characters:
        "主题二：主要人物\n现在聊聊人物。主角的性格、弱点和欲望是什么？反派是谁，或者最大的对抗力量来自哪里？还需要导师、伙伴或恋人吗？",
      world:
        "主题三：世界观设定\n你的故事里，力量体系是怎样的？这个世界的地理和政治格局是什么？请先选一个类型预设，或直接描述核心世界规则。",
      arcs: '主题四：弧结构确认\n我先按你的回答整理三段弧结构：\nArc 1 "深渊觉醒"：废柴现世到传承觉醒\nArc 2 "逆命而行"：传承代价显现到身份暴露\nArc 3 "九霄之巅"：复仇之路到站在巅峰\n这是你的意思吗？需要调整什么？',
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
      setSubmitError(
        error instanceof Error ? error.message : "总纲引导草稿保存失败。",
      );
    }
  }

  async function handleCompleteGuidedSetup(prompt: string, timestamp: string) {
    await handleCompleteGuidedSetupRequest(
      guidedSetupRequestForPrompt(prompt),
      timestamp,
    );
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

        const arcTitles =
          response.outline.arcs.map((arc) => arc.title).join("、") ||
          "默认三弧";
        const characterNames =
          response.characters.map((character) => character.name).join("、") ||
          "待定人物";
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
      setSubmitError(
        error instanceof Error ? error.message : "总纲引导暂时不可用。",
      );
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
        if (
          messages.some(
            (message) => message.id === "guided-cross-validation-guardian",
          )
        ) {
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
      setSubmitError(
        error instanceof Error ? error.message : "护法者人物创建失败。",
      );
    }
  }

  async function handleRelaxInheritanceRuleForGuidedValidation(
    timestamp: string,
  ) {
    if (!currentNovelId) {
      setSubmitError("请先创建或选择小说，再修改世界规则。");
      return;
    }

    const sourceWorldBible = guidedSetupWorldBible ?? {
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
        if (
          messages.some(
            (message) => message.id === "guided-cross-validation-rule",
          )
        ) {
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
      setSubmitError(
        error instanceof Error ? error.message : "传承规则修改失败。",
      );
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
      await deferGuidedSetupCrossValidation(
        currentNovelId,
        guidedCrossValidationFinding,
      );
      setGuidedCrossValidationQuickReplies(null);
      setGuidedCrossValidationFinding(null);
      setAgentMessages((messages) => {
        if (
          messages.some(
            (message) => message.id === "guided-cross-validation-deferred",
          )
        ) {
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
      setSubmitError(
        error instanceof Error ? error.message : "交叉校验问题暂缓失败。",
      );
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
        id: createOptimisticMessageId("user"),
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
      setSubmitError(
        error instanceof Error
          ? error.message
          : t("editor.startJobUnavailable"),
      );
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
      const response = await applyRevisionHunk(
        currentNovelId,
        currentChapterId,
        {
          hunk_id: hunk.id,
          before: hunk.before,
          after: afterOverride ?? hunk.after,
          action,
        },
      );
      setChapterPreviewText(response.content);
      if (action === "accept") {
        // 接受返修后章节正文已更新，清空流式状态让面板回退显示
        // 已更新的章节正文，而不是继续展示返修前的流式缓冲。
        resetLiveGeneration(null, currentChapterId);
      }
      setActionMessage(
        action === "accept" ? "已确认返修段落。" : "已回退返修段落。",
      );
    } catch (error) {
      setSubmitError(
        error instanceof Error
          ? error.message
          : t("editor.startJobUnavailable"),
      );
    }
  }

  return (
    <>
      <section
        data-testid="novel-v2-workbench"
        data-parity="revision.review_ui"
        data-layout="novel-agent-chat-split"
        className="flex h-[calc(100dvh-120px)] w-full max-w-none flex-col overflow-hidden xl:h-[calc(100dvh-136px)] max-lg:h-auto max-lg:overflow-visible"
      >
        {!currentNovelId ? (
          <section
            data-testid="novel-empty-editor"
            className="workbench-panel flex min-h-0 flex-1 flex-col justify-center rounded-[18px] p-6 text-center"
          >
            <h1 className="text-xl font-semibold">{t("editor.emptyTitle")}</h1>
            <p className="mt-2 text-sm text-muted-foreground">
              {t("editor.emptyDetail")}
            </p>
            <div className="mt-5 flex flex-wrap justify-center gap-3">
              <button
                type="button"
                onClick={requestCreateNovel}
                className="focus-ring inline-flex h-11 items-center gap-2 rounded-md bg-accent px-4 text-sm font-semibold text-accent-foreground"
              >
                <Plus aria-hidden="true" className="h-4 w-4" />
                {t("novel.new")}
              </button>
              <button
                type="button"
                onClick={() => navigateTo("/projects")}
                className="focus-ring inline-flex h-11 items-center gap-2 rounded-md border border-border px-4 text-sm font-semibold hover:bg-surface-raised"
              >
                <FolderOpen aria-hidden="true" className="h-4 w-4" />
                {t("nav.projects")}
              </button>
            </div>
          </section>
        ) : (
          <>
            <WritingProgressHeader
              title={currentNovelName}
              currentChapterTitle={
                currentChapterId ? currentChapterTitle : null
              }
              chapterCount={workbenchChapterCount}
              totalWords={workbenchTotalWords}
              workflowStage={workbenchWorkflowStage}
              latestJob={latestWorkbenchJob}
              writingMode={writingMode}
              writingChapterCount={writingChapterCount}
              isWriting={
                serialStartPending ||
                liveGenerationStatus === "streaming" ||
                Boolean(currentTaskId)
              }
              isAwaitingConfirmation={
                currentJobStep?.includes("blocked") ?? false
              }
              onWritingModeChange={setWritingMode}
              onWritingChapterCountChange={setWritingChapterCount}
              onRequestSerialStart={() => void handleRequestSerialStart()}
              onCancelWriting={() => void handleCancelSerialWriting()}
              onResetProject={() => setResetProjectOpen(true)}
              exportControl={
                <NovelChapterExportControl
                  chapters={workbenchChapters}
                  currentChapterId={currentChapterId}
                  isExporting={isExportingChapters}
                  onExport={(chapters) => void handleExportChapters(chapters)}
                />
              }
            />
            {actionMessage ? (
              <div
                role="status"
                className="rounded-md border border-pass/30 bg-pass/10 p-3 text-sm font-semibold text-pass"
              >
                {actionMessage}
              </div>
            ) : null}
            {submitError ? (
              <div
                role="alert"
                className="rounded-md border border-blocker/30 bg-blocker/10 p-3 text-sm font-semibold text-blocker"
              >
                <p>{submitError}</p>
              </div>
            ) : null}
            {pendingInterventionCount > 0 ? (
              <div
                role="status"
                className="rounded-md border border-important/30 bg-important/10 p-3 text-sm font-semibold text-important"
              >
                待审批：{pendingInterventionCount}
              </div>
            ) : null}
            <SeriesWorkbench
              novelTitle={currentNovelName}
              chapterTitle={
                currentChapterId ? currentChapterTitle : "未命名章节"
              }
              chapterId={currentChapterId}
              fallbackText={chapterPreviewText || draft}
              manuscriptCharCount={manuscriptCharCount}
              annotations={visibleAnnotations}
              messages={agentMessages}
              agents={workbenchAgents}
              wordCountTarget={chapterWordCountTarget}
              chapters={workbenchChapters}
              onSelectChapter={selectWorkbenchChapter}
              onCreateChapter={createChapter}
              onPublishChapterSnapshot={publishChapterSnapshot}
              onDeleteChapter={deleteChapter}
              chapterActionPending={chapterActionPending}
              onUpdateWordCountTarget={updateWorkbenchWordCountTarget}
              outlineNodes={workbenchOutlineNodes}
              hooks={workbenchHooks}
              characters={workbenchCharacters}
              relatedWorldRules={relatedWorldRules}
              dossier={workbenchDossier}
              context={workbenchContext}
              interruption={liveGenerationInterruption}
              isManuscriptLoading={
                currentChapterId !== null &&
                !hasLiveGeneratedText &&
                chapterPreviewText === null &&
                !draft
              }
              isManuscriptStreaming={liveGenerationStatus === "streaming"}
              revisionDiffHunks={revisionDiffHunks}
              decisionCards={workbenchDecisionCards}
              decisionMode={
                typeof workbenchContext.decision_mode === "string"
                  ? workbenchContext.decision_mode
                  : null
              }
              decisionPending={decisionPendingActionId !== null}
              pendingDecisionActionId={decisionPendingActionId}
              workflowStage={workbenchWorkflowStage}
              chapterPlanStatus={
                typeof workbenchContext.chapter_plan_status === "string"
                  ? workbenchContext.chapter_plan_status
                  : null
              }
              revisionPendingCount={
                revisionDiffHunks.filter((hunk) => !hunk.action).length
              }
              activeAgent={
                agentStatuses.find((agent) => agent.status === "working")
                  ?.kind ?? null
              }
              activeOperation={liveGenerationOperation}
              jobStatus={
                latestWorkbenchJob?.status ??
                (currentTaskId
                  ? (currentJobStep?.split(":")[
                      currentJobStep.split(":").length - 1
                    ] ?? null)
                  : null)
              }
              onDecisionAction={decideWorkbenchAction}
              startChoice={startChoice}
              setupChoice={setupChoice}
              setupChoiceSelected={setupChoice !== null}
              onStartChoiceSelect={selectStartChoice}
              onSetupChoiceSelect={selectSetupChoice}
              onActiveTabChange={handleWorkbenchTabChange}
              onSendMessage={sendMessageToAgent}
              onAcceptRevisionHunk={acceptRevisionHunk}
              onRevertRevisionHunk={revertRevisionHunk}
            />
          </>
        )}
      </section>
      {resetProjectOpen ? (
        <div
          className="fixed inset-0 z-50 grid place-items-center bg-black/60 p-4"
          role="dialog"
          aria-modal="true"
          aria-labelledby="reset-project-title"
        >
          <section className="w-full max-w-md rounded-[16px] border border-white/[0.1] bg-[#071013] p-5 shadow-[0_28px_100px_rgba(0,0,0,0.48)]">
            <h2
              id="reset-project-title"
              className="text-base font-semibold text-foreground"
            >
              清空并重新开始
            </h2>
            <p className="mt-2 text-sm leading-6 text-muted-foreground">
              将清空当前项目的档案、章节、修订和任务，但保留项目本身。此操作不可撤销。
            </p>
            <div className="mt-5 flex justify-end gap-2">
              <button
                type="button"
                disabled={resetProjectPending}
                onClick={() => setResetProjectOpen(false)}
                className="h-9 rounded-full border border-white/[0.1] px-4 text-xs font-semibold text-muted-foreground"
              >
                取消
              </button>
              <button
                type="button"
                disabled={resetProjectPending}
                onClick={() => void handleResetProject()}
                className="h-9 rounded-full bg-[#c45645] px-4 text-xs font-semibold text-white"
              >
                {resetProjectPending ? "清理中..." : "确认清空"}
              </button>
            </div>
          </section>
        </div>
      ) : null}
    </>
  );
}

function readinessImpactText(readiness: Parameters<typeof getCreationReadinessImpactMessages>[0]) {
  const impacts = getCreationReadinessImpactMessages(readiness);
  return impacts.length > 0
    ? `${impacts.join("；")}。`
    : "核心创作能力仍可使用，具体影响以上方检查结果为准。";
}
