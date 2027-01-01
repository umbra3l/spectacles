export interface Collection {
  id: string;
  name: string;
  parentId: string | null;
  createdAt: number;
  updatedAt: number;
}

export interface CollectionBook {
  collectionId: string;
  hash: string;
  createdAt: number;
  updatedAt: number;
}

export interface CollectionNode {
  collection: Collection;
  children: CollectionNode[];
}

export interface FlatCollection {
  collection: Collection;
  depth: number;
  /** Parent inside the built tree; null at a root (including promoted orphans/cycles). */
  parentId: string | null;
  hasChildren: boolean;
}

function byName(a: Collection, b: Collection): number {
  return (
    a.name.localeCompare(b.name, undefined, { sensitivity: "base" }) ||
    a.id.localeCompare(b.id)
  );
}

/**
 * Build a parent→children tree sorted by name at every level. Missing parents and
 * self-parents are promoted to roots; collections trapped in a parent cycle are
 * promoted in name order so every input collection appears exactly once.
 */
export function buildCollectionTree(collections: Collection[]): CollectionNode[] {
  const byId = new Map<string, Collection>();
  for (const collection of collections) {
    if (!byId.has(collection.id)) byId.set(collection.id, collection);
  }
  const childrenOf = new Map<string, Collection[]>();
  const roots: Collection[] = [];
  for (const collection of byId.values()) {
    const parentId = collection.parentId;
    if (parentId && parentId !== collection.id && byId.has(parentId)) {
      const siblings = childrenOf.get(parentId);
      if (siblings) siblings.push(collection);
      else childrenOf.set(parentId, [collection]);
    } else {
      roots.push(collection);
    }
  }
  const visited = new Set<string>();
  const build = (collection: Collection): CollectionNode => {
    visited.add(collection.id);
    const children = (childrenOf.get(collection.id) ?? [])
      .filter((child) => !visited.has(child.id))
      .sort(byName)
      .map(build);
    return { collection, children };
  };
  const tree = roots.sort(byName).map(build);
  // Anything left is inside a parent cycle disconnected from the roots.
  for (const collection of [...byId.values()].sort(byName)) {
    if (!visited.has(collection.id)) tree.push(build(collection));
  }
  return tree.sort((a, b) => byName(a.collection, b.collection));
}

/** Preorder flatten with depth, tree parent and child flag. */
export function flattenCollectionTree(tree: CollectionNode[]): FlatCollection[] {
  const out: FlatCollection[] = [];
  const walk = (nodes: CollectionNode[], depth: number, parentId: string | null) => {
    for (const node of nodes) {
      out.push({
        collection: node.collection,
        depth,
        parentId,
        hasChildren: node.children.length > 0,
      });
      walk(node.children, depth + 1, node.collection.id);
    }
  };
  walk(tree, 0, null);
  return out;
}

/** Ids below a collection in preorder; empty when the id is not in the tree. */
export function collectionDescendantIds(tree: CollectionNode[], id: string): string[] {
  const out: string[] = [];
  const find = (nodes: CollectionNode[]): CollectionNode | null => {
    for (const node of nodes) {
      if (node.collection.id === id) return node;
      const hit = find(node.children);
      if (hit) return hit;
    }
    return null;
  };
  const target = find(tree);
  if (!target) return out;
  const walk = (nodes: CollectionNode[]) => {
    for (const node of nodes) {
      out.push(node.collection.id);
      walk(node.children);
    }
  };
  walk(target.children);
  return out;
}

/**
 * Book hashes assigned to a collection or any subfolder, deduplicated while
 * keeping the membership order from `collectionBooks`.
 */
export function collectionBookHashes(
  collectionBooks: CollectionBook[],
  tree: CollectionNode[],
  collectionId: string,
): string[] {
  const ids = new Set([collectionId, ...collectionDescendantIds(tree, collectionId)]);
  const seen = new Set<string>();
  const hashes: string[] = [];
  for (const entry of collectionBooks) {
    if (!ids.has(entry.collectionId) || seen.has(entry.hash)) continue;
    seen.add(entry.hash);
    hashes.push(entry.hash);
  }
  return hashes;
}

/** Direct subfolders of `parentId`, sorted by name; ignores self-parents. */
export function collectionChildren(collections: Collection[], parentId: string): Collection[] {
  return collections
    .filter((collection) => collection.parentId === parentId && collection.id !== parentId)
    .sort(byName);
}

/** Root → collection chain for breadcrumbs; safe on orphans and cycles. */
export function collectionPath(collections: Collection[], id: string): Collection[] {
  const byId = new Map(collections.map((collection) => [collection.id, collection]));
  const path: Collection[] = [];
  const seen = new Set<string>();
  let current = byId.get(id);
  while (current && !seen.has(current.id)) {
    seen.add(current.id);
    path.unshift(current);
    current = current.parentId ? byId.get(current.parentId) : undefined;
  }
  return path;
}
