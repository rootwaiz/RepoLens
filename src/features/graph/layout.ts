import type { CommitGraph, GraphEdge, GraphNode, ReferenceDecoration } from '../../types/repository';

export interface GraphLayoutConfig {
  paddingX: number;
  paddingY: number;
  laneWidth: number;
  rowHeight: number;
  nodeRadius: number;
  labelGap: number;
  labelWidth: number;
}

export const DEFAULT_GRAPH_LAYOUT_CONFIG: GraphLayoutConfig = {
  paddingX: 28,
  paddingY: 28,
  laneWidth: 26,
  rowHeight: 42,
  nodeRadius: 5.5,
  labelGap: 22,
  labelWidth: 480,
};

export const LANE_COLORS = [
  '#a78bfa', // subtle purple accent (mainline)
  '#34d399', // emerald
  '#60a5fa', // sky blue
  '#fbbf24', // amber
  '#fb7185', // rose
  '#22d3ee', // cyan
  '#818cf8', // indigo
  '#a3e635', // lime
] as const;

export const MIN_GRAPH_ZOOM = 0.35;
export const MAX_GRAPH_ZOOM = 2.5;
export const EDGE_BUCKET_SIZE = 32;

const CHAR_NARROW = 1;
const CHAR_WIDE = 2;
const CHAR_UPPER = 3;

const ASCII_WIDTH_CLASS = (() => {
  const table = new Uint8Array(128);
  for (let c = 65; c <= 90; c += 1) {
    table[c] = CHAR_UPPER;
  }
  const wide = 'MWOQGDHNU@%&';
  for (let i = 0; i < wide.length; i += 1) {
    table[wide.charCodeAt(i)] = CHAR_WIDE;
  }
  const narrow = 'ilIjtfr1.,:;-/|! ';
  for (let i = 0; i < narrow.length; i += 1) {
    table[narrow.charCodeAt(i)] = CHAR_NARROW;
  }
  return table;
})();

export interface PillLayout {
  decoration: ReferenceDecoration;
  textShown: string;
  x: number;
  width: number;
}

export interface NodeLabelMetrics {
  shortOidWidth: number;
  pills: PillLayout[];
  extraDecorations: number;
  extraBadgeX: number;
  extraBadgeWidth: number;
  summaryStartX: number;
  summaryText: string;
  rowRightX: number;
}

export interface PositionedGraphNode {
  node: GraphNode;
  x: number;
  y: number;
  color: string;
  labelMetrics: NodeLabelMetrics;
}

export interface PositionedGraphEdge {
  edge: GraphEdge;
  id: string;
  d: string;
  color: string;
  minRow: number;
  maxRow: number;
  fromX: number;
  fromY: number;
  toX: number;
  toY: number;
}

export interface GraphLayout {
  config: GraphLayoutConfig;
  nodes: PositionedGraphNode[];
  edges: PositionedGraphEdge[];
  edgeBuckets?: PositionedGraphEdge[][];
  nodeByOid: Map<string, PositionedGraphNode>;
  laneCount: number;
  laneAreaWidth: number;
  labelStartX: number;
  contentWidth: number;
  contentHeight: number;
}

export interface GraphViewport {
  panX: number;
  panY: number;
  zoom: number;
}

export const INITIAL_GRAPH_VIEWPORT: GraphViewport = {
  panX: 0,
  panY: 0,
  zoom: 1,
};

export interface VisibleGraphSlice {
  startRow: number;
  endRow: number;
  nodes: PositionedGraphNode[];
  edges: PositionedGraphEdge[];
}

export function getLaneColor(lane: number): string {
  const safeLane = Math.max(0, Math.trunc(lane));
  return LANE_COLORS[safeLane % LANE_COLORS.length] ?? LANE_COLORS[0];
}

function round1(value: number): number {
  return Math.round(value * 10) / 10;
}

export function truncateGraphText(value: string, maxChars: number): string {
  const trimmed = value.trim();
  if (!trimmed) {
    return '(no commit message)';
  }
  if (trimmed.length <= maxChars) {
    return trimmed;
  }
  const len = trimmed.length;
  const keepCount = Math.max(1, maxChars - 1);
  let cpCount = 0;
  let cutIndex = 0;
  for (let i = 0; i < len; ) {
    const code = trimmed.charCodeAt(i);
    let step = 1;
    if (code >= 0xd800 && code <= 0xdbff && i + 1 < len) {
      const next = trimmed.charCodeAt(i + 1);
      if (next >= 0xdc00 && next <= 0xdfff) {
        step = 2;
      }
    }
    i += step;
    cpCount += 1;
    if (cpCount === keepCount) {
      cutIndex = i;
    }
    if (cpCount > maxChars) {
      return `${trimmed.slice(0, cutIndex)}…`;
    }
  }
  return trimmed;
}

export function estimateGraphTextWidth(text: string, fontSize: number, isMono: boolean): number {
  const len = text.length;
  if (isMono) {
    return len * (fontSize * 0.62);
  }
  const wDefault = fontSize * 0.56;
  const wNarrow = fontSize * 0.38;
  const wWide = fontSize * 0.78;
  const wUpper = fontSize * 0.68;
  const wCjk = fontSize * 0.98;
  let width = 0;
  for (let i = 0; i < len; i += 1) {
    const code = text.charCodeAt(i);
    if (code < 128) {
      const cls = ASCII_WIDTH_CLASS[code];
      if (cls === CHAR_NARROW) {
        width += wNarrow;
      } else if (cls === CHAR_WIDE) {
        width += wWide;
      } else if (cls === CHAR_UPPER) {
        width += wUpper;
      } else {
        width += wDefault;
      }
    } else if (code > 0x2e7f) {
      if (code >= 0xd800 && code <= 0xdbff && i + 1 < len) {
        const next = text.charCodeAt(i + 1);
        if (next >= 0xdc00 && next <= 0xdfff) {
          i += 1;
        }
      }
      width += wCjk;
    } else {
      width += wDefault;
    }
  }
  return width;
}

export function computeNodeLabelMetrics(node: GraphNode, labelStartX: number): NodeLabelMetrics {
  const shortOidWidth = Math.max(
    64,
    Math.ceil(estimateGraphTextWidth(node.shortOid, 11.5, true) + 16),
  );
  const decorations = node.decorations;
  const decCount = decorations.length;
  const visibleCount = decCount < 2 ? decCount : 2;
  const extraDecorations = decCount - visibleCount;

  let cursorX = labelStartX + shortOidWidth;
  const pills: PillLayout[] = visibleCount > 0 ? new Array<PillLayout>(visibleCount) : [];
  for (let i = 0; i < visibleCount; i += 1) {
    const decoration = decorations[i]!;
    const rawLabel = decoration.isHead ? `HEAD -> ${decoration.name}` : decoration.name;
    const textShown = truncateGraphText(rawLabel, 22);
    const width = Math.max(44, Math.ceil(estimateGraphTextWidth(textShown, 10.5, false) + 16));
    pills[i] = {
      decoration,
      textShown,
      x: cursorX,
      width,
    };
    cursorX += width + 6;
  }

  const extraBadgeX = cursorX;
  const extraBadgeWidth =
    extraDecorations > 0
      ? Math.max(28, Math.ceil(estimateGraphTextWidth(`+${extraDecorations}`, 10, true) + 12))
      : 0;
  const summaryStartX = extraDecorations > 0 ? extraBadgeX + extraBadgeWidth + 8 : cursorX;
  const summaryText = truncateGraphText(node.summary, 52);
  const summaryWidth = Math.ceil(estimateGraphTextWidth(summaryText, 12.5, false));

  return {
    shortOidWidth,
    pills,
    extraDecorations,
    extraBadgeX,
    extraBadgeWidth,
    summaryStartX,
    summaryText,
    rowRightX: summaryStartX + summaryWidth,
  };
}

export function buildEdgeSvgPath(
  edge: GraphEdge,
  config: GraphLayoutConfig,
  boundarySlot = 0,
): { d: string; fromX: number; fromY: number; toX: number; toY: number } {
  const fromX = config.paddingX + edge.fromLane * config.laneWidth;
  const fromY = config.paddingY + edge.fromRow * config.rowHeight;

  if (edge.isBoundary || edge.toRow === null || edge.toLane === null) {
    if (boundarySlot <= 0) {
      const endY = fromY + config.rowHeight * 0.72;
      return {
        d: `M ${round1(fromX)} ${round1(fromY)} L ${round1(fromX)} ${round1(endY)}`,
        fromX,
        fromY,
        toX: fromX,
        toY: endY,
      };
    }

    const endX = fromX + boundarySlot * (config.laneWidth * 0.62);
    const endY = fromY + config.rowHeight * 0.68;
    const midY = (fromY + endY) / 2;
    return {
      d: `M ${round1(fromX)} ${round1(fromY)} C ${round1(fromX)} ${round1(midY)}, ${round1(endX)} ${round1(midY)}, ${round1(endX)} ${round1(endY)}`,
      fromX,
      fromY,
      toX: endX,
      toY: endY,
    };
  }

  const toX = config.paddingX + edge.toLane * config.laneWidth;
  const toY = config.paddingY + edge.toRow * config.rowHeight;

  if (edge.fromLane === edge.toLane && edge.routeLane === edge.fromLane) {
    return {
      d: `M ${round1(fromX)} ${round1(fromY)} L ${round1(toX)} ${round1(toY)}`,
      fromX,
      fromY,
      toX,
      toY,
    };
  }

  if (edge.toRow - edge.fromRow <= 1) {
    const midY = (fromY + toY) / 2;
    return {
      d: `M ${round1(fromX)} ${round1(fromY)} C ${round1(fromX)} ${round1(midY)}, ${round1(toX)} ${round1(midY)}, ${round1(toX)} ${round1(toY)}`,
      fromX,
      fromY,
      toX,
      toY,
    };
  }

  const routeX = config.paddingX + edge.routeLane * config.laneWidth;
  let d = `M ${round1(fromX)} ${round1(fromY)}`;
  let currY = fromY;

  if (edge.routeLane !== edge.fromLane) {
    const segEndY = fromY + config.rowHeight;
    const midY = (fromY + segEndY) / 2;
    d += ` C ${round1(fromX)} ${round1(midY)}, ${round1(routeX)} ${round1(midY)}, ${round1(routeX)} ${round1(segEndY)}`;
    currY = segEndY;
  }

  const endStraightY = edge.routeLane !== edge.toLane ? toY - config.rowHeight : toY;
  if (endStraightY > currY) {
    d += ` L ${round1(routeX)} ${round1(endStraightY)}`;
  }

  if (edge.routeLane !== edge.toLane) {
    const midY = (endStraightY + toY) / 2;
    d += ` C ${round1(routeX)} ${round1(midY)}, ${round1(toX)} ${round1(midY)}, ${round1(toX)} ${round1(toY)}`;
  }

  return {
    d,
    fromX,
    fromY,
    toX,
    toY,
  };
}

export function computeGraphLayout(
  graph: CommitGraph,
  overrides: Partial<GraphLayoutConfig> = {},
): GraphLayout {
  const config: GraphLayoutConfig = {
    ...DEFAULT_GRAPH_LAYOUT_CONFIG,
    ...overrides,
  };

  const effectiveLanes = Math.max(1, graph.laneCount);
  const laneAreaWidth = config.paddingX * 2 + (effectiveLanes - 1) * config.laneWidth;
  const labelStartX = laneAreaWidth + config.labelGap;

  const nodeCount = graph.nodes.length;
  const nodes = new Array<PositionedGraphNode>(nodeCount);
  const nodeByOid = new Map<string, PositionedGraphNode>();
  let maxRowRight = labelStartX + config.labelWidth;

  for (let i = 0; i < nodeCount; i += 1) {
    const node = graph.nodes[i]!;
    const labelMetrics = computeNodeLabelMetrics(node, labelStartX);
    const positioned: PositionedGraphNode = {
      node,
      x: config.paddingX + node.lane * config.laneWidth,
      y: config.paddingY + node.row * config.rowHeight,
      color: getLaneColor(node.lane),
      labelMetrics,
    };
    nodes[i] = positioned;
    nodeByOid.set(node.oid, positioned);
    if (labelMetrics.rowRightX > maxRowRight) {
      maxRowRight = labelMetrics.rowRightX;
    }
  }

  const edgeCount = graph.edges.length;
  let boundaryRows: Set<number> | null = null;
  let maxFromLane = 0;
  for (let i = 0; i < edgeCount; i += 1) {
    const edge = graph.edges[i]!;
    if (edge.fromLane > maxFromLane) {
      maxFromLane = edge.fromLane;
    }
    if (edge.isBoundary) {
      if (!boundaryRows) {
        boundaryRows = new Set<number>();
      }
      boundaryRows.add(edge.fromRow);
    }
  }

  let verticalDownOccupied: Set<number> | null = null;
  let boundaryCounts: Map<number, number> | null = null;
  const laneStride = maxFromLane + 1;
  if (boundaryRows !== null) {
    verticalDownOccupied = new Set<number>();
    boundaryCounts = new Map<number, number>();
    for (let i = 0; i < edgeCount; i += 1) {
      const edge = graph.edges[i]!;
      if (!edge.isBoundary && edge.routeLane === edge.fromLane && boundaryRows.has(edge.fromRow)) {
        verticalDownOccupied.add(edge.fromRow * laneStride + edge.fromLane);
      }
    }
  }

  const bucketCount =
    nodeCount === 0 ? 0 : Math.floor((nodeCount - 1) / EDGE_BUCKET_SIZE) + 1;
  const edgeBuckets: PositionedGraphEdge[][] = new Array<PositionedGraphEdge[]>(bucketCount);
  for (let b = 0; b < bucketCount; b += 1) {
    edgeBuckets[b] = [];
  }

  const edges = new Array<PositionedGraphEdge>(edgeCount);
  for (let idx = 0; idx < edgeCount; idx += 1) {
    const edge = graph.edges[idx]!;
    let boundarySlot = 0;
    if (edge.isBoundary && boundaryCounts && verticalDownOccupied) {
      const key = edge.fromRow * laneStride + edge.fromLane;
      const seen = boundaryCounts.get(key) ?? 0;
      boundarySlot = seen === 0 && verticalDownOccupied.has(key) ? 1 : seen;
      boundaryCounts.set(key, boundarySlot + 1);
    }

    const geometry = buildEdgeSvgPath(edge, config, boundarySlot);
    const colorLane = edge.isMergeEdge ? edge.routeLane : edge.fromLane;
    const minRow = edge.toRow === null ? edge.fromRow : Math.min(edge.fromRow, edge.toRow);
    const maxRow = edge.toRow === null ? edge.fromRow + 1 : Math.max(edge.fromRow, edge.toRow);
    const positionedEdge: PositionedGraphEdge = {
      edge,
      id: `${edge.fromOid}-${edge.toOid}-${edge.parentIndex}-${idx}`,
      d: geometry.d,
      color: getLaneColor(colorLane),
      minRow,
      maxRow,
      fromX: geometry.fromX,
      fromY: geometry.fromY,
      toX: geometry.toX,
      toY: geometry.toY,
    };
    edges[idx] = positionedEdge;

    if (bucketCount > 0 && maxRow >= 0 && minRow < nodeCount) {
      const firstBucket = Math.max(0, Math.floor(minRow / EDGE_BUCKET_SIZE));
      const lastBucket = Math.min(bucketCount - 1, Math.floor(maxRow / EDGE_BUCKET_SIZE));
      for (let b = firstBucket; b <= lastBucket; b += 1) {
        edgeBuckets[b]!.push(positionedEdge);
      }
    }
  }

  const contentWidth = graph.isEmpty
    ? 320
    : Math.max(labelStartX + config.labelWidth, maxRowRight + config.paddingX);
  const contentHeight = graph.isEmpty
    ? 200
    : config.paddingY * 2 + Math.max(0, nodes.length - 1) * config.rowHeight + 24;

  return {
    config,
    nodes,
    edges,
    edgeBuckets,
    nodeByOid,
    laneCount: graph.laneCount,
    laneAreaWidth,
    labelStartX,
    contentWidth,
    contentHeight,
  };
}

export function clampZoom(zoom: number): number {
  if (!Number.isFinite(zoom)) {
    return 1;
  }
  return Math.min(MAX_GRAPH_ZOOM, Math.max(MIN_GRAPH_ZOOM, Math.round(zoom * 100) / 100));
}

export function clampViewport(
  viewport: GraphViewport,
  layout: GraphLayout,
  containerWidth: number,
  containerHeight: number,
): GraphViewport {
  const zoom = clampZoom(viewport.zoom);
  const safeW = Math.max(1, containerWidth);
  const safeH = Math.max(1, containerHeight);

  const scaledW = layout.contentWidth * zoom;
  const scaledH = layout.contentHeight * zoom;

  const minPanX = Math.min(-40, safeW - scaledW - 24);
  const maxPanX = Math.max(24, safeW - scaledW);
  const minPanY = Math.min(-20, safeH - scaledH - 20);
  const maxPanY = Math.max(20, safeH - scaledH);

  return {
    zoom,
    panX: Math.min(maxPanX, Math.max(minPanX, viewport.panX)),
    panY: Math.min(maxPanY, Math.max(minPanY, viewport.panY)),
  };
}

export function zoomAtPoint(
  viewport: GraphViewport,
  layout: GraphLayout,
  nextZoomRaw: number,
  anchorX: number,
  anchorY: number,
  containerWidth: number,
  containerHeight: number,
): GraphViewport {
  const current = clampViewport(viewport, layout, containerWidth, containerHeight);
  const nextZoom = clampZoom(nextZoomRaw);
  const prevZoom = current.zoom || 1;
  const worldX = (anchorX - current.panX) / prevZoom;
  const worldY = (anchorY - current.panY) / prevZoom;

  return clampViewport(
    {
      zoom: nextZoom,
      panX: anchorX - worldX * nextZoom,
      panY: anchorY - worldY * nextZoom,
    },
    layout,
    containerWidth,
    containerHeight,
  );
}

export function computeFitViewport(
  layout: GraphLayout,
  containerWidth: number,
  containerHeight: number,
): GraphViewport {
  const safeW = Math.max(240, containerWidth);
  const safeH = Math.max(180, containerHeight);

  if (layout.nodes.length === 0) {
    return INITIAL_GRAPH_VIEWPORT;
  }

  // Fit the lane diagram + primary label column horizontally; avoid shrinking 2,000-row
  // histories vertically to unreadable dots.
  const targetWidth = Math.max(320, layout.laneAreaWidth + 360);
  const widthZoom = (safeW - 24) / targetWidth;
  const fitZoom =
    layout.nodes.length <= 12
      ? Math.min(widthZoom, (safeH - 24) / layout.contentHeight, 1.1)
      : Math.min(widthZoom, 1.1);

  return clampViewport(
    {
      zoom: Math.max(MIN_GRAPH_ZOOM, fitZoom),
      panX: 0,
      panY: 0,
    },
    layout,
    safeW,
    safeH,
  );
}

export function panToNode(
  viewport: GraphViewport,
  layout: GraphLayout,
  node: PositionedGraphNode,
  containerWidth: number,
  containerHeight: number,
): GraphViewport {
  const safeW = Math.max(240, containerWidth);
  const safeH = Math.max(180, containerHeight);
  const current = clampViewport(viewport, layout, safeW, safeH);
  const zoom = current.zoom;
  const marginLeft = Math.min(24, layout.config.paddingX * zoom);
  const marginRight = Math.min(160, safeW * 0.3);
  const marginTop = Math.min(24, layout.config.paddingY * zoom);
  const marginBottom = Math.min(44, safeH * 0.25);

  const screenX = node.x * zoom + current.panX;
  const screenY = node.y * zoom + current.panY;

  let nextPanX = current.panX;
  let nextPanY = current.panY;

  if (screenX < marginLeft) {
    nextPanX = marginLeft - node.x * zoom;
  } else if (screenX > safeW - marginRight) {
    nextPanX = safeW - marginRight - node.x * zoom;
  }

  if (screenY < marginTop) {
    nextPanY = marginTop - node.y * zoom;
  } else if (screenY > safeH - marginBottom) {
    nextPanY = safeH - marginBottom - node.y * zoom;
  }

  if (nextPanX === current.panX && nextPanY === current.panY) {
    return current;
  }

  return clampViewport(
    {
      zoom,
      panX: nextPanX,
      panY: nextPanY,
    },
    layout,
    safeW,
    safeH,
  );
}

/** Compute the visible `[startRow, endRow]` window for a viewport height + overscan. */
export function computeVisibleRowRange(
  layout: GraphLayout,
  viewport: GraphViewport,
  containerHeight: number,
  overscanRows = 8,
): { startRow: number; endRow: number } {
  if (layout.nodes.length === 0) {
    return { startRow: 0, endRow: -1 };
  }

  const safeH = Math.max(240, containerHeight);
  const zoom = viewport.zoom || 1;
  const worldTop = -viewport.panY / zoom;
  const worldBottom = (safeH - viewport.panY) / zoom;

  const rawStart = Math.floor((worldTop - layout.config.paddingY) / layout.config.rowHeight);
  const rawEnd = Math.ceil((worldBottom - layout.config.paddingY) / layout.config.rowHeight);

  const startRow = Math.max(0, rawStart - overscanRows);
  const endRow = Math.min(layout.nodes.length - 1, rawEnd + overscanRows);
  return { startRow, endRow };
}

/** Slice visible nodes and intersecting edges for an already-computed `[startRow, endRow]` window. */
export function sliceVisibleGraphRows(
  layout: GraphLayout,
  startRow: number,
  endRow: number,
): VisibleGraphSlice {
  if (layout.nodes.length === 0 || startRow > endRow) {
    return {
      startRow,
      endRow,
      nodes: [],
      edges: [],
    };
  }

  const clampedStart = Math.max(0, startRow);
  const clampedEnd = Math.min(layout.nodes.length - 1, endRow);
  if (clampedStart > clampedEnd) {
    return {
      startRow,
      endRow,
      nodes: [],
      edges: [],
    };
  }

  const nodes = layout.nodes.slice(clampedStart, clampedEnd + 1);
  let edges: PositionedGraphEdge[];

  if (layout.edgeBuckets) {
    const buckets = layout.edgeBuckets;
    if (buckets.length === 0) {
      edges = [];
    } else {
      const firstBucket = Math.floor(clampedStart / EDGE_BUCKET_SIZE);
      const lastBucket = Math.min(buckets.length - 1, Math.floor(clampedEnd / EDGE_BUCKET_SIZE));
      if (firstBucket > lastBucket) {
        edges = [];
      } else if (firstBucket === lastBucket) {
        const bucket = buckets[firstBucket];
        edges = [];
        if (bucket) {
          for (let i = 0; i < bucket.length; i += 1) {
            const item = bucket[i]!;
            if (item.maxRow >= clampedStart && item.minRow <= clampedEnd) {
              edges.push(item);
            }
          }
        }
      } else {
        const seen = new Set<PositionedGraphEdge>();
        edges = [];
        for (let b = firstBucket; b <= lastBucket; b += 1) {
          const bucket = buckets[b];
          if (!bucket) {
            continue;
          }
          for (let i = 0; i < bucket.length; i += 1) {
            const item = bucket[i]!;
            if (item.maxRow >= clampedStart && item.minRow <= clampedEnd && !seen.has(item)) {
              seen.add(item);
              edges.push(item);
            }
          }
        }
      }
    }
  } else {
    edges = layout.edges.filter(
      (item) => item.maxRow >= clampedStart && item.minRow <= clampedEnd,
    );
  }

  return {
    startRow,
    endRow,
    nodes,
    edges,
  };
}

export function sliceVisibleGraph(
  layout: GraphLayout,
  viewport: GraphViewport,
  containerHeight: number,
  overscanRows = 8,
): VisibleGraphSlice {
  if (layout.nodes.length === 0) {
    return {
      startRow: 0,
      endRow: -1,
      nodes: [],
      edges: [],
    };
  }

  const { startRow, endRow } = computeVisibleRowRange(
    layout,
    viewport,
    containerHeight,
    overscanRows,
  );
  return sliceVisibleGraphRows(layout, startRow, endRow);
}
