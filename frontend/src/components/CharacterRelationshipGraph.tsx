import { useMemo } from "react";
import { Network } from "lucide-react";

import type { CharacterResponse } from "../api/client";

type RelationshipEdge = {
  id: string;
  source: string;
  target: string;
  type: string;
  description?: string;
};

function stringField(record: Record<string, unknown>, keys: string[]): string | null {
  for (const key of keys) {
    const value = record[key];
    if (typeof value === "string" && value.trim()) {
      return value.trim();
    }
  }

  return null;
}

function relationshipEdges(characters: CharacterResponse[]): RelationshipEdge[] {
  const nameById = new Map(characters.map((character) => [character.id, character.name]));
  const edges: RelationshipEdge[] = [];

  for (const character of characters) {
    for (const [index, relationship] of character.relationships.entries()) {
      if (!relationship || typeof relationship !== "object") {
        continue;
      }

      const record = relationship as Record<string, unknown>;
      const rawTarget = stringField(record, ["target", "target_id", "character_id", "name"]);
      if (!rawTarget) {
        continue;
      }

      const target = nameById.get(rawTarget) ?? rawTarget;
      const type = stringField(record, ["type", "relation", "kind"]) ?? "关系";
      const description = stringField(record, ["description", "notes", "summary"]);

      edges.push({
        id: `${character.id}-${rawTarget}-${index}`,
        source: character.name,
        target,
        type,
        description: description ?? undefined,
      });
    }
  }

  return edges;
}

export function CharacterRelationshipGraph({ characters }: { characters: CharacterResponse[] }) {
  // PERF-14：关系边不再每次渲染重算，仅在人物列表变化时重建。
  const edges = useMemo(() => relationshipEdges(characters), [characters]);

  return (
    <div className="mt-4 rounded-md border border-border bg-background p-3">
      <div className="flex items-center gap-2 text-sm font-semibold">
        <Network aria-hidden="true" className="h-4 w-4 text-muted-foreground" />
        人物关系图
      </div>

      <div className="mt-3 flex flex-wrap gap-2">
        {characters.map((character) => (
          <span
            key={character.id}
            className="rounded-md border border-border bg-surface-raised px-2 py-1 text-xs font-semibold"
          >
            {character.name}
          </span>
        ))}
      </div>

      {edges.length === 0 ? (
        <p className="mt-3 rounded-md bg-surface-raised px-3 py-2 text-sm text-muted-foreground">
          暂无人物关系
        </p>
      ) : (
        <div className="mt-3 grid gap-2">
          {edges.map((edge) => (
            <div key={edge.id} className="rounded-md bg-surface-raised px-3 py-2 text-sm">
              <p className="font-semibold">
                {edge.source} -&gt; {edge.target}
              </p>
              <p className="mt-1 text-xs text-muted-foreground">
                {edge.description ? `${edge.type}：${edge.description}` : edge.type}
              </p>
            </div>
          ))}
        </div>
      )}
    </div>
  );
}
