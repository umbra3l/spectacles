import { describe, expect, it } from "vitest";
import {
  buildCollectionTree,
  collectionBookHashes,
  collectionChildren,
  collectionDescendantIds,
  collectionPath,
  flattenCollectionTree,
  type Collection,
  type CollectionBook,
} from "./collections";

function collection(id: string, name: string, parentId: string | null = null): Collection {
  return { id, name, parentId, createdAt: 1, updatedAt: 1 };
}

function membership(collectionId: string, hash: string): CollectionBook {
  return { collectionId, hash, createdAt: 1, updatedAt: 1 };
}

const collections: Collection[] = [
  collection("fiction", "Fiction"),
  collection("scifi", "Sci-Fi", "fiction"),
  collection("classics", "Classics", "fiction"),
  collection("research", "Research"),
  collection("papers", "Papers", "research"),
];

describe("buildCollectionTree", () => {
  it("nests children under parents and sorts each level by name", () => {
    const tree = buildCollectionTree(collections);
    expect(tree.map((node) => node.collection.id)).toEqual(["fiction", "research"]);
    expect(tree[0].children.map((node) => node.collection.id)).toEqual(["classics", "scifi"]);
    expect(tree[1].children.map((node) => node.collection.id)).toEqual(["papers"]);
  });

  it("promotes orphans and self-parents to roots", () => {
    const tree = buildCollectionTree([
      collection("orphan", "Orphan", "missing"),
      collection("self", "Self", "self"),
      collection("normal", "Normal"),
    ]);
    expect(tree.map((node) => node.collection.id)).toEqual(["normal", "orphan", "self"]);
  });

  it("breaks parent cycles without dropping or duplicating nodes", () => {
    const tree = buildCollectionTree([
      collection("a", "Alpha", "b"),
      collection("b", "Beta", "a"),
      collection("c", "Child", "a"),
      collection("root", "Root"),
    ]);
    const flat = flattenCollectionTree(tree);
    expect(flat.map((item) => item.collection.id).sort()).toEqual(["a", "b", "c", "root"]);
    expect(flat.map((item) => item.collection.id)).toEqual(["a", "b", "c", "root"]);
  });

  it("ignores duplicate ids", () => {
    const tree = buildCollectionTree([collection("x", "One"), collection("x", "Two")]);
    expect(tree).toHaveLength(1);
    expect(tree[0].collection.name).toBe("One");
  });
});

describe("flattenCollectionTree", () => {
  it("flattens in preorder with depth, parent and child flag", () => {
    const flat = flattenCollectionTree(buildCollectionTree(collections));
    expect(
      flat.map((item) => [item.collection.id, item.depth, item.parentId, item.hasChildren]),
    ).toEqual([
      ["fiction", 0, null, true],
      ["classics", 1, "fiction", false],
      ["scifi", 1, "fiction", false],
      ["research", 0, null, true],
      ["papers", 1, "research", false],
    ]);
  });
});

describe("collectionDescendantIds", () => {
  it("lists nested ids in preorder, excluding the collection itself", () => {
    const tree = buildCollectionTree(collections);
    expect(collectionDescendantIds(tree, "fiction")).toEqual(["classics", "scifi"]);
    expect(collectionDescendantIds(tree, "research")).toEqual(["papers"]);
    expect(collectionDescendantIds(tree, "scifi")).toEqual([]);
    expect(collectionDescendantIds(tree, "missing")).toEqual([]);
  });
});

describe("collectionBookHashes", () => {
  const tree = buildCollectionTree(collections);
  const memberships: CollectionBook[] = [
    membership("fiction", "b1"),
    membership("papers", "b3"),
    membership("research", "b2"),
    membership("scifi", "b1"),
    membership("scifi", "b4"),
    membership("research", "b1"),
  ];

  it("aggregates subfolders, dedupes and preserves membership order", () => {
    expect(collectionBookHashes(memberships, tree, "fiction")).toEqual(["b1", "b4"]);
    expect(collectionBookHashes(memberships, tree, "research")).toEqual(["b3", "b2", "b1"]);
  });

  it("returns only direct members for leaf and unknown collections", () => {
    expect(collectionBookHashes(memberships, tree, "scifi")).toEqual(["b1", "b4"]);
    expect(collectionBookHashes(memberships, tree, "unknown")).toEqual([]);
  });
});

describe("collectionChildren", () => {
  it("returns direct subfolders sorted by name and ignores self-parents", () => {
    expect(collectionChildren(collections, "fiction").map((item) => item.id)).toEqual([
      "classics",
      "scifi",
    ]);
    expect(collectionChildren(collections, "scifi")).toEqual([]);
    const cyclic = [collection("a", "A", "a"), collection("b", "B", "a")];
    expect(collectionChildren(cyclic, "a").map((item) => item.id)).toEqual(["b"]);
  });
});

describe("collectionPath", () => {
  it("returns the root-to-collection breadcrumb", () => {
    expect(collectionPath(collections, "scifi").map((item) => item.name)).toEqual([
      "Fiction",
      "Sci-Fi",
    ]);
    expect(collectionPath(collections, "research").map((item) => item.name)).toEqual(["Research"]);
  });

  it("handles missing ids and parent cycles without looping", () => {
    expect(collectionPath(collections, "missing")).toEqual([]);
    const cyclic = [collection("a", "A", "b"), collection("b", "B", "a")];
    expect(collectionPath(cyclic, "a").map((item) => item.id)).toHaveLength(2);
  });
});
