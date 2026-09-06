#!/usr/bin/env node
/**
 * 从后端导出的 JSON Schema 生成工作台契约的 TS 类型（零依赖）。
 *
 * 输入：src/contracts/generated/novel-workbench-v1.schema.json
 *   （由 novelforge-core 的 contracts.rs 经 schemars 派生，cargo test 时同步写出）
 * 输出：src/contracts/generated/novel-workbench-v1.d.ts
 *   （类型定义 + NOVEL_WORKBENCH_CONTRACT_VERSION 常量）
 *
 * 仅支持本 schema 用到的 JSON Schema 草案 07 子集：
 * object / array / enum / string / number / integer / boolean / null /
 * oneOf / anyOf / allOf(单元素) / $ref / required / properties。
 * 遇到子集之外的关键字立即报错，避免静默生成错误类型。
 *
 * 用法：在 frontend 目录运行 `npm run generate:contract-types`。
 */
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const schemaPath = resolve(
  scriptDir,
  "../src/contracts/generated/novel-workbench-v1.schema.json",
);
const outputPath = resolve(
  scriptDir,
  "../src/contracts/generated/novel-workbench-v1.d.ts",
);

const schema = JSON.parse(readFileSync(schemaPath, "utf8"));

// VERSION 常量与根类型名来自根 schema：契约版本的权威值写在
// WorkbenchSnapshot 的文档注释里（由 Rust 测试保证与常量一致）。
const contractVersion = extractContractVersion(schema.description);
const rootTypeName = schema.title;
if (!rootTypeName || !/^[\w$]+$/.test(rootTypeName)) {
  throw new Error(`根 schema 缺少合法的 title，无法命名根类型：${String(rootTypeName)}`);
}

const definitions = schema.definitions ?? {};

/** 将 JSON Schema 节点转换为 TS 类型表达式。 */
function toTsType(node) {
  if (node === true || node == null) {
    return "unknown";
  }
  if (node === false) {
    return "never";
  }
  if (typeof node !== "object") {
    throw new Error(`不支持的 schema 节点：${JSON.stringify(node)}`);
  }

  // $ref 可与兄弟键（如 description）并存，类型以 $ref 为准。
  if (typeof node.$ref === "string") {
    return refToTypeName(node.$ref);
  }
  if (node.allOf) {
    if (node.allOf.length !== 1) {
      throw new Error("仅支持单元素的 allOf");
    }
    return toTsType(node.allOf[0]);
  }
  for (const combiner of ["oneOf", "anyOf"]) {
    if (node[combiner]) {
      return node[combiner].map(toTsType).join(" | ");
    }
  }
  if (Array.isArray(node.enum)) {
    return node.enum.map((value) => JSON.stringify(value)).join(" | ");
  }
  if (Array.isArray(node.type)) {
    return node.type.map((t) => toTsType({ ...node, type: t })).join(" | ");
  }

  switch (node.type) {
    case "string":
    case "boolean":
    case "null":
      return node.type;
    case "integer":
    case "number":
      return "number";
    case "array":
      return `${wrapUnion(toTsType(node.items ?? true))}[]`;
    case "object":
      return toTsObject(node);
    case undefined:
      // 无 type 的空 schema（如开放 Value 字段）表示任意值。
      return "unknown";
    default:
      throw new Error(`不支持的 schema type：${String(node.type)}`);
  }
}

function toTsObject(node) {
  const properties = Object.entries(node.properties ?? {});
  if (properties.length === 0) {
    // 无属性约束的对象：键集合开放（本契约的开放对象均属此类）。
    return "Record<string, unknown>";
  }
  // 后端（serde）默认允许未知字段，对应 schema 未写 additionalProperties:
  // false 的开放对象，生成 index signature 忠实反映这一点。
  const open = node.additionalProperties !== false;
  const required = new Set(node.required ?? []);
  const lines = properties.map(([key, propertySchema]) => {
    const name = propertyName(key);
    const optional = required.has(key) ? "" : "?";
    const doc = jsDoc(propertySchema?.description, "  ");
    const type = toTsType(propertySchema);
    return `${doc}  ${name}${optional}: ${type};`;
  });
  if (open) {
    lines.push("  [key: string]: unknown;");
  }
  return ["{", ...lines, "}"].join("\n");
}

function refToTypeName(ref) {
  const match = /^#\/definitions\/([\w$]+)$/.exec(ref);
  if (!match) {
    throw new Error(`不支持的 $ref 形式：${ref}`);
  }
  const name = match[1];
  if (!(name in definitions)) {
    throw new Error(`$ref 指向未定义的 schema：${ref}`);
  }
  return name;
}

function propertyName(key) {
  return /^[\w$]+$/.test(key) ? key : JSON.stringify(key);
}

/** 含联合类型的数组元素需要加括号，如 `(A | B)[]`。 */
function wrapUnion(type) {
  return type.includes(" | ") ? `(${type})` : type;
}

function jsDoc(description, indent = "") {
  if (!description) {
    return "";
  }
  const lines = String(description)
    .split("\n")
    .map((line) => {
      const trimmed = line.trimEnd();
      return trimmed ? `${indent} * ${trimmed}` : `${indent} *`;
    });
  return [`${indent}/**`, ...lines, `${indent} */`, ""].join("\n");
}

function extractContractVersion(description) {
  const match = /novel-workbench\/v\d+/.exec(description ?? "");
  if (!match) {
    throw new Error(
      "根 schema 的 description 未声明契约版本（应为 WorkbenchSnapshot 文档注释中的 novel-workbench/vN）",
    );
  }
  return match[0];
}

function definitionComment(name, node) {
  const description = node?.description;
  if (description) {
    return jsDoc(description);
  }
  return jsDoc(`${name}（由后端契约导出）。`);
}

const outLines = [
  "// 本文件由 frontend/scripts/generate-contract-types.mjs 自动生成，请勿手改。",
  "// 来源 schema：src/contracts/generated/novel-workbench-v1.schema.json",
  "//   （由 crates/novelforge-core/src/contracts.rs 经 schemars 导出，cargo test 时同步校验）。",
  "// 重新生成：在 frontend 目录运行 npm run generate:contract-types。",
  "",
  `export declare const NOVEL_WORKBENCH_CONTRACT_VERSION: ${JSON.stringify(contractVersion)};`,
  "",
];

for (const [name, node] of Object.entries(definitions)) {
  if (!/^[\w$]+$/.test(name)) {
    throw new Error(`definition 名不是合法 TS 标识符：${name}`);
  }
  outLines.push(definitionComment(name, node));
  outLines.push(`export type ${name} = ${toTsType(node)};`);
  outLines.push("");
}

outLines.push(definitionComment(rootTypeName, schema));
outLines.push(`export type ${rootTypeName} = ${toTsType(schema)};`);

mkdirSync(dirname(outputPath), { recursive: true });
writeFileSync(outputPath, `${outLines.join("\n").replace(/\n+$/, "\n")}\n`);
console.log(
  `已生成 ${outputPath}（契约版本 ${contractVersion}，共 ${Object.keys(definitions).length + 1} 个类型）`,
);
