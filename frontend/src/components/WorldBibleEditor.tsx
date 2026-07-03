import { BookOpen, Clock3, Landmark, Pencil, Scale, Trash2 } from "lucide-react";
import { useEffect, useState } from "react";

import type { WorldBibleResponse } from "../api/client";

type WorldBibleEditorProps = {
  worldBible: WorldBibleResponse | null;
  onSubmitSetting?: (setting: { name: string; category: string; description: string }) => void;
  onSubmitRule?: (rule: { description: string; scope: string; breakable: boolean }) => void;
  onSubmitLocation?: (location: {
    name: string;
    location_type: string;
    description: string;
    parent_id?: string;
  }) => void;
  onSubmitTimelineEvent?: (event: { name: string; era: string; description: string }) => void;
  onDeleteEntry?: (section: "settings" | "rules" | "locations" | "timeline", index: number) => void;
  onUpdateEntry?: (
    section: "settings" | "rules" | "locations" | "timeline",
    index: number,
    value: Record<string, unknown>,
  ) => void;
};

function asRecord(value: unknown): Record<string, unknown> {
  return value && typeof value === "object" ? (value as Record<string, unknown>) : {};
}

function textField(record: Record<string, unknown>, keys: string[], fallback = "未命名"): string {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "string" && value.trim().length > 0) {
      return value;
    }
  }

  return fallback;
}

function boolField(record: Record<string, unknown>, key: string): boolean | null {
  return typeof record[key] === "boolean" ? record[key] : null;
}

function numberField(record: Record<string, unknown>, key: string): number | null {
  return typeof record[key] === "number" ? record[key] : null;
}

function graphPositionField(record: Record<string, unknown>): LocationNodeOffset | null {
  const value = record.graph_position;
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    return null;
  }

  const position = value as Record<string, unknown>;
  return typeof position.x === "number" && typeof position.y === "number"
    ? { x: position.x, y: position.y }
    : null;
}

function stringListField(record: Record<string, unknown>, key: string): string[] {
  const value = record[key];
  return Array.isArray(value)
    ? value.filter((entry): entry is string => typeof entry === "string" && entry.trim().length > 0)
    : [];
}

function characterRequirementLabels(value: unknown): string[] {
  if (!Array.isArray(value)) {
    return [];
  }

  return value.flatMap((entry) => {
    const record = asRecord(entry);
    const role = textField(record, ["role_description", "role", "name"], "");
    if (!role) {
      return [];
    }

    const minCount = numberField(record, "min_count");
    const aliveLabel = boolField(record, "must_be_alive") ? "必须在世" : "可不在世";
    return [`${role} · 至少 ${minCount ?? 1} 人 · ${aliveLabel}`];
  });
}

function matchesFilter(value: unknown, keyword: string): boolean {
  if (!keyword) {
    return true;
  }

  return JSON.stringify(value).toLowerCase().includes(keyword);
}

function ruleConflictHints(rules: unknown[]): string[] {
  const seen = new Map<string, boolean>();
  const conflicts = new Set<string>();

  for (const rule of rules) {
    const record = asRecord(rule);
    const description = textField(record, ["description", "name", "title", "id"], "").trim();
    const breakable = boolField(record, "breakable");
    if (!description || breakable === null) {
      continue;
    }

    const scope = textField(record, ["scope", "rule_type", "type"], "Rule").trim();
    const key = `${scope}\n${description}`;
    const previous = seen.get(key);
    if (previous !== undefined && previous !== breakable) {
      conflicts.add(`${scope} 规则“${description}”的可打破状态互相矛盾`);
    }
    seen.set(key, breakable);
  }

  return Array.from(conflicts);
}

function SectionTitle({
  icon: Icon,
  label,
}: {
  icon: typeof BookOpen;
  label: string;
}) {
  return (
    <div className="flex items-center gap-2 text-sm font-semibold">
      <Icon aria-hidden="true" className="h-4 w-4 text-primary" />
      {label}
    </div>
  );
}

function EmptyState() {
  return <p className="rounded-md bg-surface-raised px-3 py-2 text-sm text-muted-foreground">暂无条目</p>;
}

type WorldBibleSection = "settings" | "rules" | "locations" | "timeline";
type BulkDeleteScope = "all" | "settings";
type DeletedWorldBibleEntry = {
  section: WorldBibleSection;
  index: number;
  value: Record<string, unknown>;
};
type LocationNodeOffset = {
  x: number;
  y: number;
};
type LocationNodeDragState = {
  nodeId: string;
  nodeIndex: number;
  startClientX: number;
  startClientY: number;
  startX: number;
  startY: number;
};
type WorldSettingTemplate = {
  name: string;
  category: string;
  description: string;
};

const LOCATION_GRAPH_OFFSETS_STORAGE_KEY = "novelforge.worldBible.locationGraphOffsets";
const WORLD_SETTING_TEMPLATES: WorldSettingTemplate[] = [
  {
    name: "标准修仙体系",
    category: "power",
    description: "炼气→筑基→金丹→元婴→化神，每一境界都需要资源、心性与劫数共同推进。",
  },
  {
    name: "都市金手指",
    category: "power",
    description: "主角拥有可成长的异常能力，但每次使用都会带来资源、名声或关系代价。",
  },
  {
    name: "末世生存规则",
    category: "survival",
    description: "资源、庇护所、感染风险和群体信任共同决定角色能否长期存活。",
  },
];

function loadLocationNodeOffsets(): Record<string, LocationNodeOffset> {
  try {
    const rawOffsets = window.localStorage.getItem(LOCATION_GRAPH_OFFSETS_STORAGE_KEY);
    if (!rawOffsets) {
      return {};
    }

    const parsed = JSON.parse(rawOffsets) as unknown;
    if (!parsed || typeof parsed !== "object" || Array.isArray(parsed)) {
      return {};
    }

    return Object.fromEntries(
      Object.entries(parsed as Record<string, unknown>).flatMap(([nodeId, value]) => {
        if (!value || typeof value !== "object" || Array.isArray(value)) {
          return [];
        }
        const record = value as Record<string, unknown>;
        return typeof record.x === "number" && typeof record.y === "number"
          ? [[nodeId, { x: record.x, y: record.y }]]
          : [];
      }),
    );
  } catch {
    return {};
  }
}

export function WorldBibleEditor({
  worldBible,
  onSubmitSetting,
  onSubmitRule,
  onSubmitLocation,
  onSubmitTimelineEvent,
  onDeleteEntry,
  onUpdateEntry,
}: WorldBibleEditorProps) {
  const [settingName, setSettingName] = useState("");
  const [settingCategory, setSettingCategory] = useState("");
  const [settingDescription, setSettingDescription] = useState("");
  const [ruleDescription, setRuleDescription] = useState("");
  const [ruleScope, setRuleScope] = useState("Hard");
  const [ruleBreakable, setRuleBreakable] = useState(false);
  const [locationName, setLocationName] = useState("");
  const [locationType, setLocationType] = useState("");
  const [locationDescription, setLocationDescription] = useState("");
  const [locationParent, setLocationParent] = useState("");
  const [eventName, setEventName] = useState("");
  const [eventEra, setEventEra] = useState("");
  const [eventDescription, setEventDescription] = useState("");
  const [filterText, setFilterText] = useState("");
  const [activeSettingCategory, setActiveSettingCategory] = useState("");
  const [editingEntry, setEditingEntry] = useState<{
    section: "settings" | "rules" | "locations" | "timeline";
    index: number;
  } | null>(null);
  const [editingJson, setEditingJson] = useState("");
  const [editingSettingName, setEditingSettingName] = useState("");
  const [editingSettingCategory, setEditingSettingCategory] = useState("");
  const [editingSettingDescription, setEditingSettingDescription] = useState("");
  const [editingRuleDescription, setEditingRuleDescription] = useState("");
  const [editingRuleScope, setEditingRuleScope] = useState("Hard");
  const [editingRuleBreakable, setEditingRuleBreakable] = useState(false);
  const [editingLocationName, setEditingLocationName] = useState("");
  const [editingLocationType, setEditingLocationType] = useState("");
  const [editingLocationParent, setEditingLocationParent] = useState("");
  const [editingLocationDescription, setEditingLocationDescription] = useState("");
  const [editingEventName, setEditingEventName] = useState("");
  const [editingEventEra, setEditingEventEra] = useState("");
  const [editingEventDescription, setEditingEventDescription] = useState("");
  const [editingError, setEditingError] = useState<string | null>(null);
  const [bulkDeleteScope, setBulkDeleteScope] = useState<BulkDeleteScope | null>(null);
  const [deletedBatchStack, setDeletedBatchStack] = useState<DeletedWorldBibleEntry[][]>([]);
  const [locationNodeOffsets, setLocationNodeOffsets] = useState<Record<string, LocationNodeOffset>>(
    loadLocationNodeOffsets,
  );
  const [locationNodeDrag, setLocationNodeDrag] = useState<LocationNodeDragState | null>(null);
  const settings = Array.isArray(worldBible?.settings) ? worldBible.settings : [];
  const rules = Array.isArray(worldBible?.rules) ? worldBible.rules : [];
  const locations = Array.isArray(worldBible?.locations) ? worldBible.locations : [];
  const timeline = Array.isArray(worldBible?.timeline) ? worldBible.timeline : [];
  const filterKeyword = filterText.trim().toLowerCase();
  const filteredSettings = settings
    .map((value, index) => ({ value, index }))
    .filter((entry) => matchesFilter(entry.value, filterKeyword));
  const filteredRules = rules
    .map((value, index) => ({ value, index }))
    .filter((entry) => matchesFilter(entry.value, filterKeyword));
  const filteredLocations = locations
    .map((value, index) => ({ value, index }))
    .filter((entry) => matchesFilter(entry.value, filterKeyword));
  const filteredTimeline = timeline
    .map((value, index) => ({ value, index }))
    .filter((entry) => matchesFilter(entry.value, filterKeyword));
  const filteredEntryCount =
    filteredSettings.length + filteredRules.length + filteredLocations.length + filteredTimeline.length;
  const deleteFilteredEntries = (
    section: WorldBibleSection,
    entries: { value: unknown; index: number }[],
  ) => {
    [...entries]
      .sort((left, right) => right.index - left.index)
      .forEach((entry) => onDeleteEntry?.(section, entry.index));
  };
  const collectDeletedEntries = (
    section: WorldBibleSection,
    entries: { value: unknown; index: number }[],
  ): DeletedWorldBibleEntry[] =>
    entries.map((entry) => ({
      section,
      index: entry.index,
      value: asRecord(entry.value),
    }));
  const bulkDeleteCounts = {
    settings: filteredSettings.length,
    rules: bulkDeleteScope === "settings" ? 0 : filteredRules.length,
    locations: bulkDeleteScope === "settings" ? 0 : filteredLocations.length,
    timeline: bulkDeleteScope === "settings" ? 0 : filteredTimeline.length,
  };
  const bulkDeleteTotal =
    bulkDeleteCounts.settings + bulkDeleteCounts.rules + bulkDeleteCounts.locations + bulkDeleteCounts.timeline;

  useEffect(() => {
    if (!locationNodeDrag) {
      return undefined;
    }
    const drag = locationNodeDrag;

    function handlePointerMove(event: PointerEvent) {
      const nextX = Math.round(drag.startX + event.clientX - drag.startClientX);
      const nextY = Math.round(drag.startY + event.clientY - drag.startClientY);
      setLocationNodeOffsets((current) => ({
        ...current,
        [drag.nodeId]: { x: nextX, y: nextY },
      }));
      const location = locations[drag.nodeIndex];
      if (location) {
        onUpdateEntry?.("locations", drag.nodeIndex, {
          ...asRecord(location),
          graph_position: { x: nextX, y: nextY },
        });
      }
    }

    function handlePointerUp() {
      setLocationNodeDrag(null);
    }

    window.addEventListener("pointermove", handlePointerMove);
    window.addEventListener("pointerup", handlePointerUp);
    return () => {
      window.removeEventListener("pointermove", handlePointerMove);
      window.removeEventListener("pointerup", handlePointerUp);
    };
  }, [locationNodeDrag, locations, onUpdateEntry]);

  useEffect(() => {
    window.localStorage.setItem(
      LOCATION_GRAPH_OFFSETS_STORAGE_KEY,
      JSON.stringify(locationNodeOffsets),
    );
  }, [locationNodeOffsets]);
  const handleBulkDeleteFilteredEntries = () => {
    const deletedEntries = [
      ...collectDeletedEntries("settings", filteredSettings),
      ...(bulkDeleteScope === "settings" ? [] : collectDeletedEntries("rules", filteredRules)),
      ...(bulkDeleteScope === "settings" ? [] : collectDeletedEntries("locations", filteredLocations)),
      ...(bulkDeleteScope === "settings" ? [] : collectDeletedEntries("timeline", filteredTimeline)),
    ];
    setDeletedBatchStack((stack) => [...stack, deletedEntries]);
    deleteFilteredEntries("settings", filteredSettings);
    if (bulkDeleteScope !== "settings") {
      deleteFilteredEntries("rules", filteredRules);
      deleteFilteredEntries("locations", filteredLocations);
      deleteFilteredEntries("timeline", filteredTimeline);
    }
    setBulkDeleteScope(null);
  };
  const ruleConflicts = ruleConflictHints(rules);
  const settingCategories = new Map<string, typeof filteredSettings>();
  for (const entry of filteredSettings) {
    const category = textField(asRecord(entry.value), ["category", "kind", "type"], "general");
    const group = settingCategories.get(category);
    if (group) {
      group.push(entry);
    } else {
      settingCategories.set(category, [entry]);
    }
  }
  const settingCategoryGroups = Array.from(settingCategories.entries()).map(([category, entries]) => ({
    category,
    entries,
  }));
  const selectedSettingCategory =
    settingCategoryGroups.find((group) => group.category === activeSettingCategory) ??
    settingCategoryGroups[0] ??
    null;
  const handleBulkDeleteFilteredSettings = () => {
    setBulkDeleteScope("settings");
  };
  const handleUndoBulkDelete = () => {
    const lastDeletedBatch = deletedBatchStack[deletedBatchStack.length - 1] ?? [];
    [...lastDeletedBatch]
      .sort((left, right) => left.index - right.index)
      .forEach((entry) => onUpdateEntry?.(entry.section, entry.index, entry.value));
    setDeletedBatchStack((stack) => stack.slice(0, -1));
  };
  const [activeLocationIndex, setActiveLocationIndex] = useState(0);
  const [locationGraphMode, setLocationGraphMode] = useState<"tree" | "network">("tree");
  const [locationGraphZoom, setLocationGraphZoom] = useState(1);
  const [locationGraphLayoutPass, setLocationGraphLayoutPass] = useState(0);
  const locationNodes = filteredLocations.map(({ value: location, index }) => {
    const record = asRecord(location);
    const title = textField(record, ["name", "title", "id"]);
    return {
      index,
      title,
      id: textField(record, ["id", "location_id", "name", "title"], title),
      type: textField(record, ["location_type", "type", "category"], "location"),
      parentId: textField(record, ["parent_id", "parent", "parent_name"], ""),
      description: textField(record, ["description", "summary"], "暂无描述"),
      graphPosition: graphPositionField(record),
    };
  });
  const locationTitleById = new Map<string, string>();
  for (const node of locationNodes) {
    locationTitleById.set(node.id, node.title);
    locationTitleById.set(node.title, node.title);
  }
  const locationEdges = locationNodes
    .filter((node) => node.parentId)
    .map((node) => ({
      ...node,
      parentTitle: locationTitleById.get(node.parentId) ?? node.parentId,
    }));
  const locationChildrenByParent = new Map<string, { parentTitle: string; children: typeof locationNodes }>();
  for (const node of locationNodes) {
    if (!node.parentId) {
      continue;
    }

    const parentTitle = locationTitleById.get(node.parentId) ?? node.parentId;
    const group = locationChildrenByParent.get(node.parentId);
    if (group) {
      group.children.push(node);
    } else {
      locationChildrenByParent.set(node.parentId, { parentTitle, children: [node] });
    }
  }
  const locationHierarchy = Array.from(locationChildrenByParent.values());
  const locationNodeById = new Map<string, (typeof locationNodes)[number]>();
  for (const node of locationNodes) {
    locationNodeById.set(node.id, node);
    locationNodeById.set(node.title, node);
  }
  const locationDepthByIndex = new Map<number, number>();
  function locationDepth(node: (typeof locationNodes)[number], visiting = new Set<number>()): number {
    const cached = locationDepthByIndex.get(node.index);
    if (cached) {
      return cached;
    }
    if (!node.parentId || visiting.has(node.index)) {
      locationDepthByIndex.set(node.index, 1);
      return 1;
    }

    const parent = locationNodeById.get(node.parentId);
    if (!parent) {
      locationDepthByIndex.set(node.index, 1);
      return 1;
    }

    const nextVisiting = new Set(visiting);
    nextVisiting.add(node.index);
    const depth = locationDepth(parent, nextVisiting) + 1;
    locationDepthByIndex.set(node.index, depth);
    return depth;
  }
  const locationLayerMap = new Map<number, typeof locationNodes>();
  for (const node of locationNodes) {
    const depth = locationDepth(node);
    const layer = locationLayerMap.get(depth);
    if (layer) {
      layer.push(node);
    } else {
      locationLayerMap.set(depth, [node]);
    }
  }
  const locationLayers = Array.from(locationLayerMap.entries())
    .sort(([left], [right]) => left - right)
    .map(([depth, nodes]) => ({ depth, nodes }));
  const activeLocation =
    locationNodes.find((node) => node.index === activeLocationIndex) ?? locationNodes[0] ?? null;
  const activeLocationParent = activeLocation?.parentId
    ? locationTitleById.get(activeLocation.parentId) ?? activeLocation.parentId
    : "";
  const locationGraphZoomLabel = Math.round(locationGraphZoom * 100);

  const locationSubtreeSpanByIndex = new Map<number, number>();
  function locationSubtreeRowSpan(node: (typeof locationNodes)[number], visiting = new Set<number>()): number {
    const cached = locationSubtreeSpanByIndex.get(node.index);
    if (cached) {
      return cached;
    }
    if (visiting.has(node.index)) {
      return 1;
    }

    const nextVisiting = new Set(visiting);
    nextVisiting.add(node.index);
    const childCandidates = [
      ...(locationChildrenByParent.get(node.id)?.children ?? []),
      ...(node.title !== node.id ? (locationChildrenByParent.get(node.title)?.children ?? []) : []),
    ];
    const children = childCandidates.filter(
      (child, childIndex) => childCandidates.findIndex((candidate) => candidate.index === child.index) === childIndex,
    );
    const span = children.reduce((total, child) => total + locationSubtreeRowSpan(child, nextVisiting), 1);
    locationSubtreeSpanByIndex.set(node.index, span);
    return span;
  }

  function autoArrangeLocationGraph() {
    const nextOffsets: Record<string, LocationNodeOffset> = {};
    for (const layer of locationLayers) {
      let nextRow = 0;
      layer.nodes.forEach((node) => {
        nextOffsets[node.id] = {
          x: (layer.depth - 1) * 180,
          y: nextRow * 64,
        };
        nextRow += locationSubtreeRowSpan(node);
      });
    }
    setLocationNodeOffsets(nextOffsets);
    setLocationGraphLayoutPass((pass) => pass + 1);
  }

  function forceArrangeLocationGraph() {
    const nextOffsets: Record<string, LocationNodeOffset> = {};
    for (const layer of locationLayers) {
      const nodesByParent = new Map<string, typeof locationNodes>();
      for (const node of layer.nodes) {
        const parentKey = node.parentId || "__root__";
        const siblings = nodesByParent.get(parentKey);
        if (siblings) {
          siblings.push(node);
        } else {
          nodesByParent.set(parentKey, [node]);
        }
      }

      for (const siblings of nodesByParent.values()) {
        const center = (siblings.length - 1) / 2;
        siblings.forEach((node, siblingIndex) => {
          const parentNode = node.parentId ? locationNodeById.get(node.parentId) : null;
          const parentOffset = parentNode ? nextOffsets[parentNode.id] : { x: 0, y: 0 };
          nextOffsets[node.id] = {
            x: (layer.depth - 1) * 160,
            y: parentOffset.y + Math.round((siblingIndex - center) * 120),
          };
        });
      }
    }
    setLocationNodeOffsets(nextOffsets);
    setLocationGraphLayoutPass((pass) => pass + 1);
  }

  function handleSubmitSetting() {
    const name = settingName.trim();
    if (!name || !onSubmitSetting) {
      return;
    }

    onSubmitSetting({
      name,
      category: settingCategory.trim() || "general",
      description: settingDescription.trim(),
    });
    setSettingName("");
    setSettingCategory("");
    setSettingDescription("");
  }

  function applySettingTemplate(template: WorldSettingTemplate) {
    setSettingName(template.name);
    setSettingCategory(template.category);
    setSettingDescription(template.description);
  }

  function handleSubmitRule() {
    const description = ruleDescription.trim();
    if (!description || !onSubmitRule) {
      return;
    }

    onSubmitRule({
      description,
      scope: ruleScope,
      breakable: ruleBreakable,
    });
    setRuleDescription("");
    setRuleBreakable(false);
  }

  function handleSubmitLocation() {
    const name = locationName.trim();
    if (!name || !onSubmitLocation) {
      return;
    }

    const parent = locationParent.trim();
    onSubmitLocation({
      name,
      location_type: locationType.trim() || "location",
      description: locationDescription.trim(),
      ...(parent ? { parent_id: parent } : {}),
    });
    setLocationName("");
    setLocationType("");
    setLocationDescription("");
    setLocationParent("");
  }

  function handleSubmitTimelineEvent() {
    const name = eventName.trim();
    if (!name || !onSubmitTimelineEvent) {
      return;
    }

    onSubmitTimelineEvent({
      name,
      era: eventEra.trim() || "未定时代",
      description: eventDescription.trim(),
    });
    setEventName("");
    setEventEra("");
    setEventDescription("");
  }

  function handleStartEdit(
    section: "settings" | "rules" | "locations" | "timeline",
    index: number,
    value: unknown,
  ) {
    const record = asRecord(value);
    setEditingEntry({ section, index });
    setEditingJson(JSON.stringify(value, null, 2));
    if (section === "settings") {
      setEditingSettingName(textField(record, ["name", "title", "id"], ""));
      setEditingSettingCategory(textField(record, ["category", "kind", "type"], "general"));
      setEditingSettingDescription(textField(record, ["description", "summary", "content"], ""));
      setEditingRuleDescription("");
      setEditingRuleScope("Hard");
      setEditingRuleBreakable(false);
      setEditingLocationName("");
      setEditingLocationType("");
      setEditingLocationParent("");
      setEditingLocationDescription("");
      setEditingEventName("");
      setEditingEventEra("");
      setEditingEventDescription("");
    } else if (section === "rules") {
      setEditingSettingName("");
      setEditingSettingCategory("");
      setEditingSettingDescription("");
      setEditingRuleDescription(textField(record, ["description", "name", "title", "id"], ""));
      setEditingRuleScope(textField(record, ["scope", "rule_type", "type"], "Hard"));
      setEditingRuleBreakable(boolField(record, "breakable") ?? false);
      setEditingLocationName("");
      setEditingLocationType("");
      setEditingLocationParent("");
      setEditingLocationDescription("");
      setEditingEventName("");
      setEditingEventEra("");
      setEditingEventDescription("");
    } else if (section === "locations") {
      setEditingSettingName("");
      setEditingSettingCategory("");
      setEditingSettingDescription("");
      setEditingRuleDescription("");
      setEditingRuleScope("Hard");
      setEditingRuleBreakable(false);
      setEditingLocationName(textField(record, ["name", "title", "id"], ""));
      setEditingLocationType(textField(record, ["location_type", "type", "category"], "location"));
      setEditingLocationParent(textField(record, ["parent_id", "parent", "parent_name"], ""));
      setEditingLocationDescription(textField(record, ["description", "summary"], ""));
      setEditingEventName("");
      setEditingEventEra("");
      setEditingEventDescription("");
    } else if (section === "timeline") {
      setEditingSettingName("");
      setEditingSettingCategory("");
      setEditingSettingDescription("");
      setEditingRuleDescription("");
      setEditingRuleScope("Hard");
      setEditingRuleBreakable(false);
      setEditingLocationName("");
      setEditingLocationType("");
      setEditingLocationParent("");
      setEditingLocationDescription("");
      setEditingEventName(textField(record, ["name", "title", "event", "id"], ""));
      setEditingEventEra(textField(record, ["era", "time", "chapter"], "未定时代"));
      setEditingEventDescription(textField(record, ["description", "summary"], ""));
    } else {
      setEditingSettingName("");
      setEditingSettingCategory("");
      setEditingSettingDescription("");
      setEditingRuleDescription("");
      setEditingRuleScope("Hard");
      setEditingRuleBreakable(false);
      setEditingLocationName("");
      setEditingLocationType("");
      setEditingLocationParent("");
      setEditingLocationDescription("");
      setEditingEventName("");
      setEditingEventEra("");
      setEditingEventDescription("");
    }
    setEditingError(null);
  }

  function handleSaveEdit() {
    if (!editingEntry || !onUpdateEntry) {
      return;
    }

    if (editingEntry.section === "settings") {
      const name = editingSettingName.trim();
      if (!name) {
        setEditingError("设定名称不能为空");
        return;
      }
      onUpdateEntry("settings", editingEntry.index, {
        name,
        category: editingSettingCategory.trim() || "general",
        description: editingSettingDescription.trim(),
      });
      setEditingEntry(null);
      setEditingJson("");
      setEditingSettingName("");
      setEditingSettingCategory("");
      setEditingSettingDescription("");
      setEditingRuleDescription("");
      setEditingRuleScope("Hard");
      setEditingRuleBreakable(false);
      setEditingLocationName("");
      setEditingLocationType("");
      setEditingLocationParent("");
      setEditingLocationDescription("");
      setEditingEventName("");
      setEditingEventEra("");
      setEditingEventDescription("");
      setEditingError(null);
      return;
    }

    if (editingEntry.section === "rules") {
      const description = editingRuleDescription.trim();
      if (!description) {
        setEditingError("规则描述不能为空");
        return;
      }
      onUpdateEntry("rules", editingEntry.index, {
        description,
        scope: editingRuleScope,
        breakable: editingRuleBreakable,
      });
      setEditingEntry(null);
      setEditingJson("");
      setEditingRuleDescription("");
      setEditingRuleScope("Hard");
      setEditingRuleBreakable(false);
      setEditingEventName("");
      setEditingEventEra("");
      setEditingEventDescription("");
      setEditingError(null);
      return;
    }

    if (editingEntry.section === "locations") {
      const name = editingLocationName.trim();
      if (!name) {
        setEditingError("地点名称不能为空");
        return;
      }
      const parent = editingLocationParent.trim();
      onUpdateEntry("locations", editingEntry.index, {
        name,
        location_type: editingLocationType.trim() || "location",
        description: editingLocationDescription.trim(),
        ...(parent ? { parent_id: parent } : {}),
      });
      setEditingEntry(null);
      setEditingJson("");
      setEditingLocationName("");
      setEditingLocationType("");
      setEditingLocationParent("");
      setEditingLocationDescription("");
      setEditingEventName("");
      setEditingEventEra("");
      setEditingEventDescription("");
      setEditingError(null);
      return;
    }

    if (editingEntry.section === "timeline") {
      const name = editingEventName.trim();
      if (!name) {
        setEditingError("历史事件不能为空");
        return;
      }
      onUpdateEntry("timeline", editingEntry.index, {
        name,
        era: editingEventEra.trim() || "未定时代",
        description: editingEventDescription.trim(),
      });
      setEditingEntry(null);
      setEditingJson("");
      setEditingEventName("");
      setEditingEventEra("");
      setEditingEventDescription("");
      setEditingError(null);
      return;
    }

    let value: unknown;
    try {
      value = JSON.parse(editingJson);
    } catch {
      setEditingError("JSON 格式无效");
      return;
    }
    if (!value || typeof value !== "object" || Array.isArray(value)) {
      setEditingError("条目必须是 JSON 对象");
      return;
    }

    onUpdateEntry(editingEntry.section, editingEntry.index, value as Record<string, unknown>);
    setEditingEntry(null);
    setEditingJson("");
    setEditingSettingName("");
    setEditingSettingCategory("");
    setEditingSettingDescription("");
    setEditingRuleDescription("");
    setEditingRuleScope("Hard");
    setEditingRuleBreakable(false);
    setEditingLocationName("");
    setEditingLocationType("");
    setEditingLocationParent("");
    setEditingLocationDescription("");
    setEditingEventName("");
    setEditingEventEra("");
    setEditingEventDescription("");
    setEditingError(null);
  }

  function editButton(
    section: "settings" | "rules" | "locations" | "timeline",
    index: number,
    value: unknown,
    label: string,
  ) {
    if (!onUpdateEntry) {
      return null;
    }

    return (
      <button
        type="button"
        aria-label={label}
        onClick={() => handleStartEdit(section, index, value)}
        className="focus-ring inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-border text-muted-foreground hover:text-foreground"
      >
        <Pencil aria-hidden="true" className="h-4 w-4" />
      </button>
    );
  }

  function deleteButton(
    section: "settings" | "rules" | "locations" | "timeline",
    index: number,
    label: string,
  ) {
    if (!onDeleteEntry) {
      return null;
    }

    return (
      <button
        type="button"
        aria-label={label}
        onClick={() => onDeleteEntry(section, index)}
        className="focus-ring inline-flex h-8 w-8 shrink-0 items-center justify-center rounded-md border border-border text-muted-foreground hover:text-foreground"
      >
        <Trash2 aria-hidden="true" className="h-4 w-4" />
      </button>
    );
  }

  return (
    <div className="workbench-panel rounded-lg p-5">
      <div className="flex items-center justify-between gap-3">
        <div className="flex items-center gap-2 text-sm font-medium text-muted-foreground">
          <BookOpen aria-hidden="true" className="h-4 w-4" />
          世界观编辑器
        </div>
        {worldBible ? (
          <span className="rounded-full bg-muted px-2 py-1 text-xs font-semibold text-muted-foreground">
            v{worldBible.version}
          </span>
        ) : null}
      </div>

      <div className="mt-4 grid gap-4">
        <div className="grid gap-2 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
          <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
            筛选世界观条目
            <input
              value={filterText}
              onChange={(event) => {
                setFilterText(event.target.value);
                setActiveSettingCategory("");
                setActiveLocationIndex(0);
                setBulkDeleteScope(null);
              }}
              placeholder="按名称、类别、规则、地点或时代筛选"
              className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
            />
          </label>
          {onDeleteEntry && filterKeyword && filteredEntryCount > 0 ? (
            <button
              type="button"
              onClick={() => setBulkDeleteScope("all")}
              className="focus-ring inline-flex h-10 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold text-muted-foreground hover:text-foreground"
            >
              批量删除筛选条目
            </button>
          ) : null}
        </div>

        {bulkDeleteScope && bulkDeleteTotal > 0 ? (
          <div className="rounded-md border border-warning/40 bg-warning/10 px-3 py-2 text-sm">
            <div className="flex flex-wrap items-start justify-between gap-3">
              <div>
                <p className="font-semibold text-foreground">批量删除预览</p>
                <p className="mt-1 text-muted-foreground">将删除 {bulkDeleteTotal} 条筛选命中条目</p>
                <div className="mt-2 flex flex-wrap gap-2 text-xs font-semibold text-muted-foreground">
                  {bulkDeleteCounts.settings > 0 ? <span>设定 {bulkDeleteCounts.settings} 条</span> : null}
                  {bulkDeleteCounts.rules > 0 ? <span>规则 {bulkDeleteCounts.rules} 条</span> : null}
                  {bulkDeleteCounts.locations > 0 ? <span>地点/势力 {bulkDeleteCounts.locations} 条</span> : null}
                  {bulkDeleteCounts.timeline > 0 ? <span>历史事件 {bulkDeleteCounts.timeline} 条</span> : null}
                </div>
              </div>
              <div className="flex shrink-0 flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() => setBulkDeleteScope(null)}
                  className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
                >
                  取消批量删除
                </button>
                <button
                  type="button"
                  onClick={handleBulkDeleteFilteredEntries}
                  className="focus-ring inline-flex h-9 items-center justify-center rounded-md bg-blocker px-3 text-sm font-semibold text-blocker-foreground"
                >
                  确认批量删除
                </button>
              </div>
            </div>
          </div>
        ) : null}

        {onUpdateEntry && deletedBatchStack.length > 0 ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-md border border-border bg-surface-raised px-3 py-2 text-sm">
            <span className="font-semibold text-muted-foreground">
              可撤销 {deletedBatchStack.length} 批，最近批量删除{" "}
              {deletedBatchStack[deletedBatchStack.length - 1]?.length ?? 0} 条世界观条目
            </span>
            <button
              type="button"
              onClick={handleUndoBulkDelete}
              className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
            >
              撤销批量删除
            </button>
          </div>
        ) : null}

        {editingEntry ? (
          <div className="rounded-md border border-border bg-surface-raised p-3">
            {editingEntry.section === "settings" ? (
              <div className="grid gap-3">
                <p className="text-sm font-semibold">编辑设定</p>
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  编辑设定名称
                  <input
                    value={editingSettingName}
                    onChange={(event) => {
                      setEditingSettingName(event.target.value);
                      setEditingError(null);
                    }}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    编辑设定类别
                    <input
                      value={editingSettingCategory}
                      onChange={(event) => setEditingSettingCategory(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    编辑设定描述
                    <input
                      value={editingSettingDescription}
                      onChange={(event) => setEditingSettingDescription(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                </div>
              </div>
            ) : editingEntry.section === "rules" ? (
              <div className="grid gap-3">
                <p className="text-sm font-semibold">编辑世界规则</p>
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  编辑规则描述
                  <input
                    value={editingRuleDescription}
                    onChange={(event) => {
                      setEditingRuleDescription(event.target.value);
                      setEditingError(null);
                    }}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    编辑规则类型
                    <select
                      value={editingRuleScope}
                      onChange={(event) => setEditingRuleScope(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    >
                      <option value="Hard">Hard</option>
                      <option value="Soft">Soft</option>
                      <option value="Cultural">Cultural</option>
                    </select>
                  </label>
                  <label className="flex h-10 items-center gap-2 text-xs font-semibold text-muted-foreground">
                    <input
                      type="checkbox"
                      checked={editingRuleBreakable}
                      onChange={(event) => setEditingRuleBreakable(event.target.checked)}
                    />
                    编辑规则可打破
                  </label>
                </div>
              </div>
            ) : editingEntry.section === "locations" ? (
              <div className="grid gap-3">
                <p className="text-sm font-semibold">编辑地点/势力</p>
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  编辑地点名称
                  <input
                    value={editingLocationName}
                    onChange={(event) => {
                      setEditingLocationName(event.target.value);
                      setEditingError(null);
                    }}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    编辑地点类型
                    <input
                      value={editingLocationType}
                      onChange={(event) => setEditingLocationType(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    编辑上级地点
                    <input
                      value={editingLocationParent}
                      onChange={(event) => setEditingLocationParent(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                </div>
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  编辑地点描述
                  <input
                    value={editingLocationDescription}
                    onChange={(event) => setEditingLocationDescription(event.target.value)}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
              </div>
            ) : editingEntry.section === "timeline" ? (
              <div className="grid gap-3">
                <p className="text-sm font-semibold">编辑历史事件</p>
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  编辑事件名称
                  <input
                    value={editingEventName}
                    onChange={(event) => {
                      setEditingEventName(event.target.value);
                      setEditingError(null);
                    }}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    编辑时代
                    <input
                      value={editingEventEra}
                      onChange={(event) => setEditingEventEra(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    编辑事件描述
                    <input
                      value={editingEventDescription}
                      onChange={(event) => setEditingEventDescription(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                </div>
              </div>
            ) : (
              <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                编辑条目 JSON
                <textarea
                  value={editingJson}
                  onChange={(event) => {
                    setEditingJson(event.target.value);
                    setEditingError(null);
                  }}
                  className="focus-ring min-h-32 rounded-md border border-border bg-surface px-3 py-2 font-mono text-sm text-foreground"
                />
              </label>
            )}
            {editingError ? <p className="mt-2 text-xs font-semibold text-blocker">{editingError}</p> : null}
            <div className="mt-3 flex flex-wrap gap-2">
              <button
                type="button"
                onClick={handleSaveEdit}
                className="focus-ring inline-flex h-9 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground"
              >
                保存编辑
              </button>
              <button
                type="button"
                onClick={() => {
                  setEditingEntry(null);
                  setEditingJson("");
                  setEditingSettingName("");
                  setEditingSettingCategory("");
                  setEditingSettingDescription("");
                  setEditingRuleDescription("");
                  setEditingRuleScope("Hard");
                  setEditingRuleBreakable(false);
                  setEditingLocationName("");
                  setEditingLocationType("");
                  setEditingLocationParent("");
                  setEditingLocationDescription("");
                  setEditingEventName("");
                  setEditingEventEra("");
                  setEditingEventDescription("");
                  setEditingError(null);
                }}
                className="focus-ring inline-flex h-9 items-center justify-center rounded-md border border-border px-3 text-sm font-semibold"
              >
                取消
              </button>
            </div>
          </div>
        ) : null}

        <section className="space-y-2">
          <SectionTitle icon={BookOpen} label="设定类别" />
          {onSubmitSetting ? (
            <div className="rounded-md border border-border bg-surface-raised p-3">
              <div className="grid gap-3">
                <div className="flex flex-wrap gap-2">
                  {WORLD_SETTING_TEMPLATES.map((template) => (
                    <button
                      key={template.name}
                      type="button"
                      aria-label={`应用模板 ${template.name}`}
                      onClick={() => applySettingTemplate(template)}
                      className="focus-ring rounded-md border border-border px-2 py-1 text-xs font-semibold text-muted-foreground hover:text-foreground"
                    >
                      {template.name}
                    </button>
                  ))}
                </div>
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  设定名称
                  <input
                    value={settingName}
                    onChange={(event) => setSettingName(event.target.value)}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    设定类别
                    <input
                      value={settingCategory}
                      onChange={(event) => setSettingCategory(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    设定描述
                    <input
                      value={settingDescription}
                      onChange={(event) => setSettingDescription(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                </div>
                <button
                  type="button"
                  onClick={handleSubmitSetting}
                  className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground"
                >
                  新增设定
                </button>
              </div>
            </div>
          ) : null}
          {selectedSettingCategory ? (
            <div className="grid gap-3 rounded-md border border-border bg-surface-raised p-3 md:grid-cols-[12rem_minmax(0,1fr)]">
              <div>
                <p className="text-xs font-semibold text-muted-foreground">设定类别树</p>
                <div className="mt-2 grid gap-1">
                  {settingCategoryGroups.map((group) => (
                    <button
                      key={group.category}
                      type="button"
                      aria-label={`${group.category} ${group.entries.length} 条设定`}
                      aria-current={selectedSettingCategory.category === group.category ? "true" : undefined}
                      onClick={() => setActiveSettingCategory(group.category)}
                      className="focus-ring flex items-center justify-between rounded-md border border-border px-3 py-2 text-left text-xs font-semibold text-muted-foreground aria-current:bg-accent aria-current:text-accent-foreground"
                    >
                      <span>{group.category}</span>
                      <span>{group.entries.length}</span>
                    </button>
                  ))}
                </div>
              </div>
              <div>
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <p className="text-sm font-semibold">当前类别：{selectedSettingCategory.category}</p>
                  {onDeleteEntry && filterKeyword && filteredSettings.length > 0 ? (
                    <button
                      type="button"
                      onClick={handleBulkDeleteFilteredSettings}
                      className="focus-ring inline-flex h-8 items-center justify-center rounded-md border border-border px-3 text-xs font-semibold text-muted-foreground hover:text-foreground"
                    >
                      批量删除筛选设定
                    </button>
                  ) : null}
                </div>
                <div className="mt-2 grid gap-2">
                  {selectedSettingCategory.entries.map(({ value: setting, index }) => {
                    const record = asRecord(setting);
                    const title = textField(record, ["name", "title", "id"]);
                    return (
                      <article key={index} className="rounded-md bg-surface px-3 py-2 text-sm">
                        <div className="flex items-start justify-between gap-2">
                          <h3 className="font-semibold">{title}</h3>
                          <div className="flex shrink-0 gap-1">
                            {editButton("settings", index, setting, `编辑设定 ${title}`)}
                            {deleteButton("settings", index, `删除设定 ${title}`)}
                          </div>
                        </div>
                        <p className="mt-1 leading-6 text-muted-foreground">
                          {textField(record, ["description", "summary", "content"], "暂无描述")}
                        </p>
                      </article>
                    );
                  })}
                </div>
              </div>
            </div>
          ) : (
            <EmptyState />
          )}
        </section>

        <section className="space-y-2">
          <SectionTitle icon={Scale} label="世界规则" />
          {onSubmitRule ? (
            <div className="rounded-md border border-border bg-surface-raised p-3">
              <div className="grid gap-3">
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  规则描述
                  <input
                    value={ruleDescription}
                    onChange={(event) => setRuleDescription(event.target.value)}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-[minmax(0,1fr)_auto] sm:items-end">
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    规则类型
                    <select
                      value={ruleScope}
                      onChange={(event) => setRuleScope(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    >
                      <option value="Hard">Hard</option>
                      <option value="Soft">Soft</option>
                      <option value="Cultural">Cultural</option>
                    </select>
                  </label>
                  <label className="flex h-10 items-center gap-2 text-xs font-semibold text-muted-foreground">
                    <input
                      type="checkbox"
                      checked={ruleBreakable}
                      onChange={(event) => setRuleBreakable(event.target.checked)}
                    />
                    可打破
                  </label>
                </div>
                <button
                  type="button"
                  onClick={handleSubmitRule}
                  className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground"
                >
                  新增世界规则
                </button>
              </div>
            </div>
          ) : null}
          {ruleConflicts.length > 0 ? (
            <div className="rounded-md border border-warning/40 bg-warning/10 px-3 py-2 text-sm">
              <p className="font-semibold text-foreground">规则冲突提示</p>
              <ul className="mt-1 grid gap-1 text-muted-foreground">
                {ruleConflicts.map((conflict) => (
                  <li key={conflict}>{conflict}</li>
                ))}
              </ul>
            </div>
          ) : null}
          {filteredRules.length > 0 ? (
            <div className="grid gap-2">
              {filteredRules.map(({ value: rule, index }) => {
                const record = asRecord(rule);
                const title = textField(record, ["description", "name", "title", "id"]);
                const breakable = boolField(record, "breakable");
                const brokenChapter = numberField(record, "broken_in_chapter");
                const breakCondition = textField(record, ["break_condition"], "");
                const relatedSettingId = textField(record, ["related_setting_id"], "");
                const requiredCharacters = characterRequirementLabels(record.requires_characters);
                const consequences = stringListField(record, "consequences");
                return (
                  <article key={index} className="rounded-md bg-surface-raised px-3 py-2 text-sm">
                    <div className="flex items-start justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-2">
                        <h3 className="font-semibold">{title}</h3>
                        <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-semibold text-muted-foreground">
                          {textField(record, ["scope", "rule_type", "type"], "Rule")}
                        </span>
                        {breakable !== null ? (
                          <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-semibold text-muted-foreground">
                            {breakable ? "可打破" : "不可打破"}
                          </span>
                        ) : null}
                      </div>
                      <div className="flex shrink-0 gap-1">
                        {editButton("rules", index, rule, `编辑规则 ${title}`)}
                        {deleteButton("rules", index, `删除规则 ${title}`)}
                      </div>
                    </div>
                    {brokenChapter !== null ? (
                      <p className="mt-1 text-xs font-semibold text-primary">已在第 {brokenChapter} 章打破</p>
                    ) : null}
                    {typeof record.broken_description === "string" ? (
                      <p className="mt-1 leading-6 text-muted-foreground">{record.broken_description}</p>
                    ) : null}
                    {breakCondition ? (
                      <p className="mt-2 text-xs text-muted-foreground">打破条件：{breakCondition}</p>
                    ) : null}
                    {relatedSettingId ? (
                      <p className="mt-1 text-xs text-muted-foreground">关联设定：{relatedSettingId}</p>
                    ) : null}
                    {requiredCharacters.map((label) => (
                      <p key={label} className="mt-1 text-xs text-muted-foreground">
                        角色要求：{label}
                      </p>
                    ))}
                    {consequences.length > 0 ? (
                      <p className="mt-1 text-xs text-muted-foreground">
                        后果：{consequences.join("、")}
                      </p>
                    ) : null}
                  </article>
                );
              })}
            </div>
          ) : (
            <EmptyState />
          )}
        </section>

        <section className="space-y-2">
          <SectionTitle icon={Landmark} label="地点/势力" />
          {onSubmitLocation ? (
            <div className="rounded-md border border-border bg-surface-raised p-3">
              <div className="grid gap-3">
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  地点名称
                  <input
                    value={locationName}
                    onChange={(event) => setLocationName(event.target.value)}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    地点类型
                    <input
                      value={locationType}
                      onChange={(event) => setLocationType(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    上级地点
                    <input
                      value={locationParent}
                      onChange={(event) => setLocationParent(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                </div>
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  地点描述
                  <input
                    value={locationDescription}
                    onChange={(event) => setLocationDescription(event.target.value)}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <button
                  type="button"
                  onClick={handleSubmitLocation}
                  className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground"
                >
                  新增地点/势力
                </button>
              </div>
            </div>
          ) : null}
          {filteredLocations.length > 0 ? (
            <div className="grid gap-2">
              <div className="rounded-md border border-border bg-surface-raised p-3">
                <p className="text-sm font-semibold">地点关系图</p>
                <div className="mt-2 flex flex-wrap items-center gap-2">
                  <div
                    className="inline-flex rounded-md border border-border bg-surface p-1"
                    aria-label="地点图谱布局"
                  >
                    <button
                      type="button"
                      onClick={() => setLocationGraphMode("tree")}
                      className="focus-ring rounded px-3 py-1 text-xs font-semibold text-muted-foreground aria-current:bg-accent aria-current:text-accent-foreground"
                      aria-current={locationGraphMode === "tree" ? "true" : undefined}
                    >
                      树形图谱
                    </button>
                    <button
                      type="button"
                      onClick={() => setLocationGraphMode("network")}
                      className="focus-ring rounded px-3 py-1 text-xs font-semibold text-muted-foreground aria-current:bg-accent aria-current:text-accent-foreground"
                      aria-current={locationGraphMode === "network" ? "true" : undefined}
                    >
                      网状图谱
                    </button>
                  </div>
                  <div className="inline-flex items-center gap-2 rounded-md border border-border bg-surface px-2 py-1">
                    <button
                      type="button"
                      aria-label="缩小地点图谱"
                      onClick={() =>
                        setLocationGraphZoom((zoom) => Math.max(0.6, Number((zoom - 0.2).toFixed(1))))
                      }
                      className="focus-ring rounded px-2 py-1 text-xs font-semibold"
                    >
                      -
                    </button>
                    <span className="min-w-16 text-center text-xs font-semibold text-muted-foreground">
                      缩放 {locationGraphZoomLabel}%
                    </span>
                    <button
                      type="button"
                      aria-label="放大地点图谱"
                      onClick={() =>
                        setLocationGraphZoom((zoom) => Math.min(1.8, Number((zoom + 0.2).toFixed(1))))
                      }
                      className="focus-ring rounded px-2 py-1 text-xs font-semibold"
                    >
                      +
                    </button>
                    <button
                      type="button"
                      aria-label="自动整理地点图谱"
                      onClick={autoArrangeLocationGraph}
                      className="focus-ring rounded-md border border-border px-2 py-1 text-xs font-semibold"
                    >
                      自动整理
                    </button>
                    <button
                      type="button"
                      aria-label="力导向整理地点图谱"
                      onClick={forceArrangeLocationGraph}
                      className="focus-ring rounded-md border border-border px-2 py-1 text-xs font-semibold"
                    >
                      力导向
                    </button>
                  </div>
                </div>
                {locationEdges.length > 0 ? (
                  <div className="mt-2 flex flex-wrap gap-2 text-xs font-semibold text-muted-foreground">
                    {locationEdges.map((edge) => (
                      <span key={`${edge.parentId}-${edge.id}`} className="rounded-md bg-muted px-2 py-1">
                        {edge.parentTitle} → {edge.title}
                      </span>
                    ))}
                  </div>
                ) : (
                  <p className="mt-2 text-sm text-muted-foreground">暂无上下级关系</p>
                )}
                {locationGraphMode === "tree" && locationHierarchy.length > 0 ? (
                  <div className="mt-3 grid gap-2" aria-label="地点层级视图">
                    {locationHierarchy.map((group) => (
                      <div key={group.parentTitle} className="rounded-md bg-surface px-3 py-2">
                        <p className="text-xs font-semibold text-muted-foreground">
                          {group.parentTitle} 下属 {group.children.length} 处
                        </p>
                        <div className="mt-2 flex flex-wrap gap-2">
                          {group.children.map((child) => (
                            <span
                              key={`${group.parentTitle}-${child.id}-${child.index}`}
                              className="rounded-md border border-border px-2 py-1 text-xs font-semibold text-foreground"
                            >
                              {child.title} · {child.type}
                            </span>
                          ))}
                        </div>
                      </div>
                    ))}
                  </div>
                ) : null}
                {locationGraphMode === "tree" && locationLayers.length > 0 ? (
                  <div className="mt-3 overflow-x-auto" aria-label="地点分层图谱">
                    <div className="flex min-w-max gap-3">
                      {locationLayers.map((layer) => (
                        <div
                          key={layer.depth}
                          className="w-44 shrink-0 rounded-md border border-border bg-surface px-3 py-2"
                        >
                          <p className="text-xs font-semibold text-muted-foreground">
                            第 {layer.depth} 层
                          </p>
                          <div className="mt-2 grid gap-2">
                            {layer.nodes.map((node) => (
                              <span
                                key={`${layer.depth}-${node.id}-${node.index}`}
                                className="rounded-md bg-surface-raised px-2 py-1 text-xs font-semibold text-foreground"
                              >
                                {node.title} · {node.type}
                              </span>
                            ))}
                          </div>
                        </div>
                      ))}
                    </div>
                  </div>
                ) : null}
                {locationGraphMode === "network" ? (
                  <div
                    className="mt-3 rounded-md border border-border bg-surface px-3 py-2"
                    aria-label="地点网状图谱"
                    data-zoom={locationGraphZoom}
                    data-layout-pass={locationGraphLayoutPass}
                  >
                    <div className="origin-top-left transition-transform" style={{ transform: `scale(${locationGraphZoom})` }}>
                      <div className="flex flex-wrap gap-2">
                        {locationNodes.map((node) => {
                          const offset = locationNodeOffsets[node.id] ?? node.graphPosition ?? { x: 0, y: 0 };
                          return (
                            <button
                              key={`${node.id}-${node.index}-network-node`}
                              type="button"
                              aria-label={`拖动地点节点 ${node.title}`}
                              data-x={offset.x}
                              data-y={offset.y}
                              onPointerDown={(event) => {
                                setLocationNodeDrag({
                                  nodeId: node.id,
                                  nodeIndex: node.index,
                                  startClientX: event.clientX,
                                  startClientY: event.clientY,
                                  startX: offset.x,
                                  startY: offset.y,
                                });
                              }}
                              className="focus-ring touch-none rounded-md bg-surface-raised px-2 py-1 text-left text-xs font-semibold text-foreground"
                              style={{ transform: `translate(${offset.x}px, ${offset.y}px)` }}
                            >
                              <span>{node.title} · {node.type}</span>
                              <span className="ml-2 text-muted-foreground">
                                坐标 {offset.x},{offset.y}
                              </span>
                            </button>
                          );
                        })}
                      </div>
                      {locationEdges.length > 0 ? (
                        <div className="mt-3 grid gap-2 text-xs font-semibold text-muted-foreground">
                          {locationEdges.map((edge) => (
                            <span
                              key={`${edge.parentId}-${edge.id}-network-edge`}
                              className="rounded-md border border-border px-2 py-1"
                            >
                              {edge.parentTitle} ↔ {edge.title}
                            </span>
                          ))}
                        </div>
                      ) : (
                        <p className="mt-3 text-sm text-muted-foreground">暂无关系边</p>
                      )}
                    </div>
                  </div>
                ) : null}
                <div className="mt-3 flex flex-wrap gap-2">
                  {locationNodes.map((node) => (
                    <button
                      key={`${node.id}-${node.index}`}
                      type="button"
                      aria-label={`查看地点 ${node.title}`}
                      onClick={() => setActiveLocationIndex(node.index)}
                      className="focus-ring rounded-md border border-border px-3 py-1 text-xs font-semibold aria-current:bg-accent aria-current:text-accent-foreground"
                      aria-current={activeLocation?.index === node.index ? "true" : undefined}
                    >
                      {node.title}
                    </button>
                  ))}
                </div>
                {activeLocation ? (
                  <div className="mt-3 rounded-md bg-surface px-3 py-2 text-sm">
                    <p className="font-semibold">当前地点：{activeLocation.title}</p>
                    <p className="mt-1 text-xs text-muted-foreground">{activeLocation.type}</p>
                    {activeLocationParent ? (
                      <p className="mt-1 text-xs text-muted-foreground">
                        上级地点：{activeLocationParent}
                      </p>
                    ) : null}
                    <p className="mt-2 leading-6 text-muted-foreground">
                      {activeLocation.description}
                    </p>
                  </div>
                ) : null}
              </div>
              {filteredLocations.map(({ value: location, index }) => {
                const record = asRecord(location);
                const title = textField(record, ["name", "title", "id"]);
                const parentId = textField(record, ["parent_id", "parent", "parent_name"], "");
                const parent = parentId ? locationTitleById.get(parentId) ?? parentId : "";
                return (
                  <article key={index} className="rounded-md bg-surface-raised px-3 py-2 text-sm">
                    <div className="flex items-start justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-2">
                        <h3 className="font-semibold">{title}</h3>
                        <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-semibold text-muted-foreground">
                          {textField(record, ["location_type", "type", "category"], "location")}
                        </span>
                      </div>
                      <div className="flex shrink-0 gap-1">
                        {editButton("locations", index, location, `编辑地点/势力 ${title}`)}
                        {deleteButton("locations", index, `删除地点/势力 ${title}`)}
                      </div>
                    </div>
                    {parent ? <p className="mt-1 text-xs text-muted-foreground">上级：{parent}</p> : null}
                    <p className="mt-1 leading-6 text-muted-foreground">
                      {textField(record, ["description", "summary"], "暂无描述")}
                    </p>
                  </article>
                );
              })}
            </div>
          ) : (
            <EmptyState />
          )}
        </section>

        <section className="space-y-2">
          <SectionTitle icon={Clock3} label="历史时间线" />
          {onSubmitTimelineEvent ? (
            <div className="rounded-md border border-border bg-surface-raised p-3">
              <div className="grid gap-3">
                <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                  历史事件
                  <input
                    value={eventName}
                    onChange={(event) => setEventName(event.target.value)}
                    className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                  />
                </label>
                <div className="grid gap-3 sm:grid-cols-2">
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    时代
                    <input
                      value={eventEra}
                      onChange={(event) => setEventEra(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                  <label className="grid gap-1 text-xs font-semibold text-muted-foreground">
                    事件描述
                    <input
                      value={eventDescription}
                      onChange={(event) => setEventDescription(event.target.value)}
                      className="focus-ring h-10 rounded-md border border-border bg-surface px-3 text-sm text-foreground"
                    />
                  </label>
                </div>
                <button
                  type="button"
                  onClick={handleSubmitTimelineEvent}
                  className="focus-ring inline-flex h-10 items-center justify-center rounded-md bg-accent px-3 text-sm font-semibold text-accent-foreground"
                >
                  新增历史事件
                </button>
              </div>
            </div>
          ) : null}
          {filteredTimeline.length > 0 ? (
            <div className="grid gap-2">
              <div
                aria-label="时间线横轴"
                className="overflow-x-auto rounded-md border border-border bg-surface-raised p-3"
              >
                <div className="flex min-w-max gap-3">
                  {filteredTimeline.map(({ value: event, index }) => {
                    const record = asRecord(event);
                    const title = textField(record, ["name", "title", "event", "id"]);
                    const era = textField(record, ["era", "time", "chapter"], "未定时代");
                    return (
                      <article
                        key={`timeline-axis-${index}`}
                        className="w-56 shrink-0 rounded-md bg-surface px-3 py-2 text-sm"
                      >
                        <p className="text-xs font-semibold text-muted-foreground">{era} 节点</p>
                        <h3 className="mt-2 font-semibold">{title}</h3>
                        <p className="mt-1 line-clamp-3 leading-6 text-muted-foreground">
                          {textField(record, ["description", "summary"], "暂无描述")}
                        </p>
                      </article>
                    );
                  })}
                </div>
              </div>
              {filteredTimeline.map(({ value: event, index }) => {
                const record = asRecord(event);
                const title = textField(record, ["name", "title", "event", "id"]);
                return (
                  <article key={index} className="rounded-md bg-surface-raised px-3 py-2 text-sm">
                    <div className="flex items-start justify-between gap-2">
                      <div className="flex flex-wrap items-center gap-2">
                        <h3 className="font-semibold">{title}</h3>
                        <span className="rounded-full bg-muted px-2 py-0.5 text-xs font-semibold text-muted-foreground">
                          {textField(record, ["era", "time", "chapter"], "未定时代")}
                        </span>
                      </div>
                      <div className="flex shrink-0 gap-1">
                        {editButton("timeline", index, event, `编辑历史事件 ${title}`)}
                        {deleteButton("timeline", index, `删除历史事件 ${title}`)}
                      </div>
                    </div>
                    <p className="mt-1 leading-6 text-muted-foreground">
                      {textField(record, ["description", "summary"], "暂无描述")}
                    </p>
                  </article>
                );
              })}
            </div>
          ) : (
            <EmptyState />
          )}
        </section>
      </div>
    </div>
  );
}
