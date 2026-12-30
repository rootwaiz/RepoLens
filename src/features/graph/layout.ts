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
  const chars = Array.from(trimmed);
  if (chars.length <= maxChars) {
    return trimmed;
  }
  return `${chars.slice(0, Math.max(1, maxChars - 1)).join('')}…`;
}

export function estimateGraphTextWidth(text: string, fontSize: number, isMono: boolean): number {
  if (isMono) {
    return text.length * (fontSize * 0.62);
  }
  let width = 0;
  for (const ch of text) {
    const cp = ch.codePointAt(0) ?? 0;
    if (cp > 0x2e7f) {
      width += fontSize * 0.98;
    } else if ('ilIjtfr1.,:;-/|! '.includes(ch)) {
      width += fontSize * 0.38;
    } else if ('MWOQGDHNU@%&'.includes(ch)) {
      width += fontSize * 0.78;
    } else if (ch >= 'A' && ch <= 'Z') {
      width += fontSize * 0.68;
    } else {
      width += fontSize * 0.56;
    }
  }
  return width;
}

export function computeNodeLabelMetrics(node: GraphNode, labelStartX: number): NodeLabelMetrics {
  const shortOidWidth = Math.max(
    64,
    Math.ceil(estimateGraphTextWidth(node.shortOid, 11.5, true) + 16),
  );
  const visibleDecorations = node.decorations.slice(0, 2);
  const extraDecorations = node.decorations.length - visibleDecorations.length;

  let cursorX = labelStartX + shortOidWidth;
  const pills: PillLayout[] = visibleDecorations.map((decoration) => {
    const rawLabel = decoration.isHead ? `HEAD -> ${decoration.name}` : decoration.name;
    const textShown = truncateGraphText(rawLabel, 22);
    const width = Math.max(44, Math.ceil(estimateGraphTextWidth(textShown, 10.5, false) + 16));
    const x = cursorX;
    cursorX += width + 6;
    return {
      decoration,
      textShown,
      x,
      width,
    };
  });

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
  const parts: string[] = [`M ${round1(fromX)} ${round1(fromY)}`];
  let currY = fromY;

  if (edge.routeLane !== edge.fromLane) {
    const segEndY = fromY + config.rowHeight;
    const midY = (fromY + segEndY) / 2;
    parts.push(
      `C ${round1(fromX)} ${round1(midY)}, ${round1(routeX)} ${round1(midY)}, ${round1(routeX)} ${round1(segEndY)}`,
    );
    currY = segEndY;
  }

  const endStraightY = edge.routeLane !== edge.toLane ? toY - config.rowHeight : toY;
  if (endStraightY > currY) {
    parts.push(`L ${round1(routeX)} ${round1(endStraightY)}`);
  }

  if (edge.routeLane !== edge.toLane) {
    const midY = (endStraightY + toY) / 2;
    parts.push(
      `C ${round1(routeX)} ${round1(midY)}, ${round1(toX)} ${round1(midY)}, ${round1(toX)} ${round1(toY)}`,
    );
  }

  return {
    d: parts.join(' '),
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

  const nodes: PositionedGraphNode[] = graph.nodes.map((node) => ({
    node,
    x: config.paddingX + node.lane * config.laneWidth,
    y: config.paddingY + node.row * config.rowHeight,
    color: getLaneColor(node.lane),
    labelMetrics: computeNodeLabelMetrics(node, labelStartX),
  }));

  const nodeByOid = new Map<string, PositionedGraphNode>();
  let maxRowRight = labelStartX + config.labelWidth;
  for (const item of nodes) {
    nodeByOid.set(item.node.oid, item);
    if (item.labelMetrics.rowRightX > maxRowRight) {
      maxRowRight = item.labelMetrics.rowRightX;
    }
  }

  const verticalDownOccupied = new Set<string>();
  for (const edge of graph.edges) {
    if (!edge.isBoundary && edge.routeLane === edge.fromLane) {
      verticalDownOccupied.add(`${edge.fromRow}:${edge.fromLane}`);
    }
  }

  const boundaryCounts = new Map<string, number>();
  const edges: PositionedGraphEdge[] = graph.edges.map((edge, idx) => {
    let boundarySlot = 0;
    if (edge.isBoundary) {
      const key = `${edge.fromRow}:${edge.fromLane}`;
      const seen = boundaryCounts.get(key) ?? 0;
      boundarySlot = seen === 0 && verticalDownOccupied.has(key) ? 1 : seen;
      boundaryCounts.set(key, boundarySlot + 1);
    }

    const geometry = buildEdgeSvgPath(edge, config, boundarySlot);
    const colorLane = edge.isMergeEdge ? edge.routeLane : edge.fromLane;
    const minRow = edge.toRow === null ? edge.fromRow : Math.min(edge.fromRow, edge.toRow);
    const maxRow = edge.toRow === null ? edge.fromRow + 1 : Math.max(edge.fromRow, edge.toRow);
    return {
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
  });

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

  const safeH = Math.max(240, containerHeight);
  const zoom = viewport.zoom || 1;
  const worldTop = -viewport.panY / zoom;
  const worldBottom = (safeH - viewport.panY) / zoom;

  const rawStart = Math.floor((worldTop - layout.config.paddingY) / layout.config.rowHeight);
  const rawEnd = Math.ceil((worldBottom - layout.config.paddingY) / layout.config.rowHeight);

  const startRow = Math.max(0, rawStart - overscanRows);
  const endRow = Math.min(layout.nodes.length - 1, rawEnd + overscanRows);

  const nodes = layout.nodes.slice(startRow, endRow + 1);
  const edges = layout.edges.filter(
    (item) => item.maxRow >= startRow && item.minRow <= endRow,
  );

  return {
    startRow,
    endRow,
    nodes,
    edges,
  };
}
