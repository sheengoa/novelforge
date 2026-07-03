export type CharacterChangeDetail = {
  name: string;
  rawJson: string;
  conflicts: string[];
  fieldConflicts: CharacterFieldConflict[];
  hasTraits: boolean;
  hasRelationships: boolean;
  traits: string[];
  relationships: Array<{
    target: string;
    relation: string;
    evidence?: string;
  }>;
};

export type CharacterFieldConflict = {
  category: string;
  field: string;
  currentValue: string;
  candidateValue: string;
  raw: string;
};

export function characterChangeDetailFromDescription(description: string): CharacterChangeDetail {
  const jsonText = description.startsWith("审阅人物库更新建议：")
    ? description.slice("审阅人物库更新建议：".length)
    : "";
  if (!jsonText) {
    return emptyCharacterChangeDetail();
  }

  try {
    const parsed = JSON.parse(jsonText) as {
      name?: unknown;
      conflicts?: unknown;
      traits?: unknown;
      relationships?: unknown;
    };
    const name = typeof parsed.name === "string" ? parsed.name : "";
    const conflicts = Array.isArray(parsed.conflicts)
      ? parsed.conflicts.filter((conflict): conflict is string => typeof conflict === "string")
      : [];
    const traits = Array.isArray(parsed.traits)
      ? parsed.traits.filter((trait): trait is string => typeof trait === "string")
      : [];
    const relationships = Array.isArray(parsed.relationships)
      ? parsed.relationships.flatMap((relationship) => {
          if (!relationship || typeof relationship !== "object") {
            return [];
          }
          const record = relationship as Record<string, unknown>;
          const target = typeof record.target === "string" ? record.target : "";
          const relation =
            typeof record.relation === "string"
              ? record.relation
              : typeof record.type === "string"
                ? record.type
                : "";
          if (!target && !relation) {
            return [];
          }
          return [
            {
              target,
              relation,
              evidence: typeof record.evidence === "string" ? record.evidence : undefined,
            },
          ];
        })
      : [];
    const fieldConflicts = conflicts.flatMap(parseCharacterFieldConflict);
    return {
      name,
      rawJson: JSON.stringify(parsed, null, 2),
      conflicts,
      fieldConflicts,
      hasTraits: traits.length > 0,
      hasRelationships: relationships.length > 0,
      traits,
      relationships,
    };
  } catch {
    return emptyCharacterChangeDetail();
  }
}

export function characterChangeConflictsFromDescription(description: string): string[] {
  return characterChangeDetailFromDescription(description).conflicts;
}

export function groupCharacterConflicts(conflicts: string[]): Array<{ category: string; conflicts: string[] }> {
  const groups = new Map<string, string[]>();
  for (const conflict of conflicts) {
    const category = characterConflictCategory(conflict);
    const entries = groups.get(category);
    if (entries) {
      entries.push(conflict);
    } else {
      groups.set(category, [conflict]);
    }
  }

  return Array.from(groups.entries()).map(([category, entries]) => ({ category, conflicts: entries }));
}

export function parseCharacterFieldConflict(conflict: string): CharacterFieldConflict[] {
  const lifeStatusMatch = conflict.match(
    /^人物已在第 \d+ 章标记为(.+?)，新的章节抽取仍包含出场或关系更新$/,
  );
  if (lifeStatusMatch) {
    return [
      {
        category: "生命状态",
        field: "生命状态",
        currentValue: lifeStatusMatch[1].trim(),
        candidateValue: "仍有出场或关系更新",
        raw: conflict,
      },
    ];
  }

  if (conflict === "人物当前为休眠状态，新的章节抽取仍包含出场或关系更新") {
    return [
      {
        category: "生命状态",
        field: "生命状态",
        currentValue: "休眠",
        candidateValue: "仍有出场或关系更新",
        raw: conflict,
      },
    ];
  }

  let relationshipMatch = conflict.match(
    /^关系字段冲突：(.+?) 已记录为“(.+?)”，候选为“(.+)”$/,
  );
  relationshipMatch ??= conflict.match(
    /^关系字段冲突：(.+?) 原关系为 (.+?)，新候选为 (.+)$/,
  );
  if (relationshipMatch) {
    return [
      {
        category: "关系字段",
        field: relationshipMatch[1].trim(),
        currentValue: relationshipMatch[2].trim(),
        candidateValue: relationshipMatch[3].trim(),
        raw: conflict,
      },
    ];
  }

  const characterFieldMatch = conflict.match(
    /^人物字段冲突：(.+?) 已记录为“(.+?)”，候选为“(.+)”$/,
  );
  if (characterFieldMatch) {
    const field = characterFieldMatch[1].trim();
    const currentValue = characterFieldMatch[2].trim();
    const candidateValue = characterFieldMatch[3].trim();
    const nestedJsonConflicts = expandNestedJsonFieldConflict(field, currentValue, candidateValue, conflict);
    if (nestedJsonConflicts.length > 0) {
      return nestedJsonConflicts;
    }

    return [
      {
        category: isNestedCharacterField(field) ? "嵌套字段" : "人物字段",
        field,
        currentValue,
        candidateValue,
        raw: conflict,
      },
    ];
  }

  return [];
}

function isNestedCharacterField(field: string): boolean {
  return field.includes(".") || field.includes("[");
}

function expandNestedJsonFieldConflict(
  field: string,
  currentValue: string,
  candidateValue: string,
  raw: string,
): CharacterFieldConflict[] {
  if (!isNestedCharacterField(field)) {
    return [];
  }

  const currentJson = parseJsonValue(currentValue);
  const candidateJson = parseJsonValue(candidateValue);
  if (!currentJson.parsed || !candidateJson.parsed) {
    return [];
  }
  if (!isContainerValue(currentJson.value) || !isContainerValue(candidateJson.value)) {
    return [];
  }

  return diffJsonLeaves(field, currentJson.value, candidateJson.value, raw);
}

function parseJsonValue(value: string): { parsed: true; value: unknown } | { parsed: false } {
  try {
    return { parsed: true, value: JSON.parse(value) as unknown };
  } catch {
    return { parsed: false };
  }
}

function isContainerValue(value: unknown): value is Record<string, unknown> | unknown[] {
  return value !== null && typeof value === "object";
}

function diffJsonLeaves(
  path: string,
  currentValue: unknown,
  candidateValue: unknown,
  raw: string,
): CharacterFieldConflict[] {
  if (isContainerValue(currentValue) || isContainerValue(candidateValue)) {
    const childKeys = collectJsonChildKeys(currentValue, candidateValue);
    return childKeys.flatMap((key) =>
      diffJsonLeaves(
        appendJsonPath(path, key),
        readJsonChild(currentValue, key),
        readJsonChild(candidateValue, key),
        raw,
      ),
    );
  }

  if (jsonValuesEqual(currentValue, candidateValue)) {
    return [];
  }

  return [
    {
      category: "嵌套字段",
      field: path,
      currentValue: formatJsonLeafValue(currentValue),
      candidateValue: formatJsonLeafValue(candidateValue),
      raw,
    },
  ];
}

function collectJsonChildKeys(currentValue: unknown, candidateValue: unknown): Array<string | number> {
  if (Array.isArray(currentValue) || Array.isArray(candidateValue)) {
    const length = Math.max(
      Array.isArray(currentValue) ? currentValue.length : 0,
      Array.isArray(candidateValue) ? candidateValue.length : 0,
    );
    return Array.from({ length }, (_, index) => index);
  }

  const keys = new Set<string>();
  if (isPlainRecord(currentValue)) {
    Object.keys(currentValue).forEach((key) => keys.add(key));
  }
  if (isPlainRecord(candidateValue)) {
    Object.keys(candidateValue).forEach((key) => keys.add(key));
  }
  return Array.from(keys).sort((left, right) => left.localeCompare(right, "zh-Hans-CN"));
}

function readJsonChild(value: unknown, key: string | number): unknown {
  if (Array.isArray(value) && typeof key === "number") {
    return value[key];
  }
  if (isPlainRecord(value) && typeof key === "string") {
    return value[key];
  }
  return undefined;
}

function appendJsonPath(path: string, key: string | number): string {
  return typeof key === "number" ? `${path}[${key}]` : `${path}.${key}`;
}

function isPlainRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === "object" && !Array.isArray(value);
}

function jsonValuesEqual(left: unknown, right: unknown): boolean {
  return JSON.stringify(left) === JSON.stringify(right);
}

function formatJsonLeafValue(value: unknown): string {
  if (value === undefined) {
    return "（缺失）";
  }
  if (typeof value === "string") {
    return value;
  }
  if (value === null) {
    return "null";
  }
  return JSON.stringify(value);
}

function characterConflictCategory(conflict: string): string {
  if (conflict.includes("死亡") || conflict.includes("休眠") || conflict.includes("生命")) {
    return "生命状态";
  }
  if (conflict.includes("人物字段") && /人物字段冲突：.+(?:\.|\[)/.test(conflict)) {
    return "嵌套字段";
  }
  if (conflict.includes("关系")) {
    return "关系字段";
  }
  if (conflict.includes("人物字段")) {
    return "人物字段";
  }
  return "其他冲突";
}

function emptyCharacterChangeDetail(): CharacterChangeDetail {
  return {
    name: "",
    rawJson: "",
    conflicts: [],
    fieldConflicts: [],
    hasTraits: false,
    hasRelationships: false,
    traits: [],
    relationships: [],
  };
}
