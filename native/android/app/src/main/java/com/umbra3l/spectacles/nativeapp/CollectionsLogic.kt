package com.umbra3l.spectacles.nativeapp

import com.umbra3l.spectacles.core.Collection
import com.umbra3l.spectacles.core.CollectionBook
import java.util.Locale

data class CollectionNode(val collection: Collection, val children: List<CollectionNode>)

data class FlatCollection(
    val collection: Collection,
    val depth: Int,
    val parentId: String?,
    val hasChildren: Boolean,
)

private val collectionNameOrder: Comparator<Collection> =
    compareBy<Collection> { it.name.lowercase(Locale.ROOT) }.thenBy { it.id }

/**
 * Parent→children tree sorted by name at every level. Missing parents and
 * self-parents become roots; collections trapped in a parent cycle are promoted
 * in name order so every input collection appears exactly once. Mirrors
 * `src/lib/collections.ts`.
 */
fun buildCollectionTree(collections: List<Collection>): List<CollectionNode> {
    val byId = LinkedHashMap<String, Collection>()
    for (collection in collections) if (collection.id !in byId) byId[collection.id] = collection
    val childrenOf = HashMap<String, MutableList<Collection>>()
    val roots = ArrayList<Collection>()
    for (collection in byId.values) {
        val parentId = collection.parentId
        if (parentId != null && parentId != collection.id && parentId in byId) {
            childrenOf.getOrPut(parentId) { ArrayList() }.add(collection)
        } else {
            roots.add(collection)
        }
    }
    val visited = HashSet<String>()
    fun build(collection: Collection): CollectionNode {
        visited.add(collection.id)
        val children = childrenOf[collection.id].orEmpty()
            .filter { it.id !in visited }
            .sortedWith(collectionNameOrder)
            .map { build(it) }
        return CollectionNode(collection, children)
    }
    val tree = ArrayList<CollectionNode>()
    for (root in roots.sortedWith(collectionNameOrder)) tree.add(build(root))
    // Anything left is inside a parent cycle disconnected from the roots.
    for (collection in byId.values.sortedWith(collectionNameOrder)) {
        if (collection.id !in visited) tree.add(build(collection))
    }
    return tree.sortedWith(compareBy(collectionNameOrder) { it.collection })
}

/** Preorder flatten with depth, tree parent and child flag. */
fun flattenCollectionTree(tree: List<CollectionNode>): List<FlatCollection> {
    val out = ArrayList<FlatCollection>()
    fun walk(nodes: List<CollectionNode>, depth: Int, parentId: String?) {
        for (node in nodes) {
            out.add(
                FlatCollection(
                    collection = node.collection,
                    depth = depth,
                    parentId = parentId,
                    hasChildren = node.children.isNotEmpty(),
                ),
            )
            walk(node.children, depth + 1, node.collection.id)
        }
    }
    walk(tree, 0, null)
    return out
}

/** Ids below a collection in preorder; empty when the id is not in the tree. */
fun collectionDescendantIds(tree: List<CollectionNode>, id: String): List<String> {
    val out = ArrayList<String>()
    fun find(nodes: List<CollectionNode>): CollectionNode? {
        for (node in nodes) {
            if (node.collection.id == id) return node
            val hit = find(node.children)
            if (hit != null) return hit
        }
        return null
    }
    fun walk(nodes: List<CollectionNode>) {
        for (node in nodes) {
            out.add(node.collection.id)
            walk(node.children)
        }
    }
    find(tree)?.let { walk(it.children) }
    return out
}

/**
 * Book hashes assigned to a collection or any subfolder, deduplicated while
 * keeping the membership order from `collectionBooks`.
 */
fun collectionBookHashes(
    collections: List<Collection>,
    collectionBooks: List<CollectionBook>,
    collectionId: String,
): List<String> = collectionBookHashesForTree(collectionBooks, buildCollectionTree(collections), collectionId)

private fun collectionBookHashesForTree(
    collectionBooks: List<CollectionBook>,
    tree: List<CollectionNode>,
    collectionId: String,
): List<String> {
    val ids = HashSet<String>()
    ids.add(collectionId)
    ids.addAll(collectionDescendantIds(tree, collectionId))
    val seen = HashSet<String>()
    val hashes = ArrayList<String>()
    for (entry in collectionBooks) {
        if (entry.collectionId in ids && seen.add(entry.hash)) hashes.add(entry.hash)
    }
    return hashes
}

/** Aggregate book count per collection including its subfolders. */
fun collectionBookCounts(
    collections: List<Collection>,
    collectionBooks: List<CollectionBook>,
): Map<String, Int> {
    val tree = buildCollectionTree(collections)
    return collections.associate { it.id to collectionBookHashesForTree(collectionBooks, tree, it.id).size }
}

/** Direct subfolders of [parentId], sorted by name; ignores self-parents. */
fun collectionChildren(collections: List<Collection>, parentId: String): List<Collection> =
    collections
        .filter { it.parentId == parentId && it.id != parentId }
        .sortedWith(collectionNameOrder)

/** Root → collection chain for breadcrumbs; safe on orphans and cycles. */
fun collectionPath(collections: List<Collection>, id: String): List<Collection> {
    val byId = collections.associateBy { it.id }
    val path = ArrayDeque<Collection>()
    val seen = HashSet<String>()
    var current = byId[id]
    while (current != null && seen.add(current.id)) {
        path.addFirst(current)
        current = current.parentId?.let { byId[it] }
    }
    return path
}

/** Folder paths ("Parent / Child") that directly contain [hash], in tree order. */
fun bookCollectionPaths(
    collections: List<Collection>,
    collectionBooks: List<CollectionBook>,
    hash: String,
): List<String> {
    val ids = collectionBooks.filter { it.hash == hash }.map { it.collectionId }.toSet()
    if (ids.isEmpty()) return emptyList()
    return flattenCollectionTree(buildCollectionTree(collections))
        .filter { it.collection.id in ids }
        .map { row ->
            collectionPath(collections, row.collection.id).joinToString(" / ") { it.name }
        }
}
