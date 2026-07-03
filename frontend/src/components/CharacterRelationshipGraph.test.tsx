import { render, screen } from "@testing-library/react";
import { describe, expect, it } from "vitest";

import { CharacterRelationshipGraph } from "./CharacterRelationshipGraph";

describe("CharacterRelationshipGraph", () => {
  it("renders relationship edges between known characters", () => {
    render(
      <CharacterRelationshipGraph
        characters={[
          {
            id: "char-1",
            novel_id: "novel-1",
            name: "林越",
            aliases: [],
            role: "protagonist",
            traits: [],
            relationships: [{ target: "char-2", type: "盟友", description: "共同守护秘境" }],
            arc_stage: "awakening",
            arc_beats: [],
            rule_bindings: [],
            status: "active",
          },
          {
            id: "char-2",
            novel_id: "novel-1",
            name: "苏瑶",
            aliases: [],
            role: "supporting",
            traits: [],
            relationships: [],
            arc_stage: "mentor",
            arc_beats: [],
            rule_bindings: [],
            status: "active",
          },
        ]}
      />,
    );

    expect(screen.getByText("人物关系图")).toBeTruthy();
    expect(screen.getByText("林越")).toBeTruthy();
    expect(screen.getByText("苏瑶")).toBeTruthy();
    expect(screen.getByText("林越 -> 苏瑶")).toBeTruthy();
    expect(screen.getByText("盟友：共同守护秘境")).toBeTruthy();
  });

  it("renders an empty state when no relationships are known", () => {
    render(
      <CharacterRelationshipGraph
        characters={[
          {
            id: "char-1",
            novel_id: "novel-1",
            name: "林越",
            aliases: [],
            role: "protagonist",
            traits: [],
            relationships: [],
            arc_stage: "awakening",
            arc_beats: [],
            rule_bindings: [],
            status: "active",
          },
        ]}
      />,
    );

    expect(screen.getByText("暂无人物关系")).toBeTruthy();
  });
});
