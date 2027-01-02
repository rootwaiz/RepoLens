import {
  memo,
  useCallback,
  useEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from 'react';
import {
  ChevronDown,
  ChevronUp,
  Crosshair,
  Maximize2,
  RotateCcw,
  ZoomIn,
  ZoomOut,
} from 'lucide-react';
import type { CommitGraph, GraphNode, ReferenceDecoration } from '../../types/repository';
import {
  INITIAL_GRAPH_VIEWPORT,
  clampViewport,
  computeFitViewport,
  computeGraphLayout,
  panToNode,
  sliceVisibleGraph,
  zoomAtPoint,
  type GraphViewport,
  type PositionedGraphNode,
} from './layout';

interface CommitGraphCanvasProps {
  graph: CommitGraph;
  selectedCommitOid: string | null;
  matchingCommitOids: Set<string> | null;
  isListVisible: boolean;
  onSelectCommit: (oid: string) => void;
}

const DEFAULT_VIEWPORT_SIZE = { width: 760, height: 420 };
const ZOOM_STEP = 0.2;

function round1(value: number): number {
  return Math.round(value * 10) / 10;
}

function decorationStyle(dec: ReferenceDecoration): {
  bg: string;
  border: string;
  text: string;
  label: string;
} {
  const label = dec.isHead ? `HEAD -> ${dec.name}` : dec.name;
  if (dec.isHead) {
    return {
      bg: 'rgba(139, 108, 246, 0.22)',
      border: '#8b6cf6',
      text: '#d9ceff',
      label,
    };
  }
  if (dec.kind === 'localBranch') {
    return {
      bg: 'rgba(52, 211, 153, 0.16)',
      border: 'rgba(52, 211, 153, 0.5)',
      text: '#6ee7b7',
      label,
    };
  }
  if (dec.kind === 'remoteBranch') {
    return {
      bg: 'rgba(96, 165, 250, 0.16)',
      border: 'rgba(96, 165, 250, 0.5)',
      text: '#93c5fd',
      label,
    };
  }
  return {
    bg: 'rgba(251, 191, 36, 0.16)',
    border: 'rgba(251, 191, 36, 0.5)',
    text: '#fcd34d',
    label,
  };
}

function buildNodeAriaLabel(node: GraphNode): string {
  const parts = [
    `${node.shortOid}: ${node.summary.trim() || '(no commit message)'}`,
    `lane ${node.lane + 1}`,
    `row ${node.row + 1}`,
  ];
  if (node.isMerge) {
    parts.push(`merge commit (${node.parentOids.length} parents)`);
  }
  if (node.isRoot) {
    parts.push('root commit');
  }
  if (node.hasMissingParents) {
    parts.push('boundary commit');
  }
  if (node.decorations.length > 0) {
    parts.push(
      `refs: ${node.decorations.map((d) => (d.isHead ? `HEAD -> ${d.name}` : d.name)).join(', ')}`,
    );
  }
  return parts.join(', ');
}

export const CommitGraphCanvas = memo(function CommitGraphCanvas({
  graph,
  selectedCommitOid,
  matchingCommitOids,
  isListVisible,
  onSelectCommit,
}: CommitGraphCanvasProps) {
  const containerRef = useRef<HTMLDivElement | null>(null);
  const optionRefs = useRef<Map<string, SVGGElement>>(new Map());
  const dragStateRef = useRef<{
    pointerId: number;
    startX: number;
    startY: number;
    startPanX: number;
    startPanY: number;
    moved: boolean;
  } | null>(null);
  const didDragRef = useRef(false);
  const dragResetTimerRef = useRef<number | null>(null);
  const pendingFocusOidRef = useRef<string | null>(null);

  const layout = useMemo(() => computeGraphLayout(graph), [graph]);

  const [containerSize, setContainerSize] = useState(DEFAULT_VIEWPORT_SIZE);
  const [viewport, setViewport] = useState<GraphViewport>(() => {
    if (selectedCommitOid) {
      const target = layout.nodeByOid.get(selectedCommitOid);
      if (target) {
        return panToNode(
          INITIAL_GRAPH_VIEWPORT,
          layout,
          target,
          DEFAULT_VIEWPORT_SIZE.width,
          DEFAULT_VIEWPORT_SIZE.height,
        );
      }
    }
    return INITIAL_GRAPH_VIEWPORT;
  });

  const selectionSyncKey = `${selectedCommitOid ?? ''}:${layout.nodeByOid.has(selectedCommitOid ?? '') ? '1' : '0'}`;
  const [lastSelectionSyncKey, setLastSelectionSyncKey] = useState<string>(selectionSyncKey);

  if (selectionSyncKey !== lastSelectionSyncKey) {
    setLastSelectionSyncKey(selectionSyncKey);
    if (selectedCommitOid) {
      const target = layout.nodeByOid.get(selectedCommitOid);
      if (target) {
        const next = panToNode(viewport, layout, target, containerSize.width, containerSize.height);
        if (
          next.panX !== viewport.panX ||
          next.panY !== viewport.panY ||
          next.zoom !== viewport.zoom
        ) {
          setViewport(next);
        }
      }
    }
  }

  useEffect(() => {
    const el = containerRef.current;
    if (!el) {
      return;
    }

    const updateSize = () => {
      const nextWidth = el.clientWidth > 0 ? el.clientWidth : DEFAULT_VIEWPORT_SIZE.width;
      const nextHeight = el.clientHeight > 0 ? el.clientHeight : DEFAULT_VIEWPORT_SIZE.height;
      setContainerSize((prev) =>
        prev.width === nextWidth && prev.height === nextHeight
          ? prev
          : { width: nextWidth, height: nextHeight },
      );
    };

    updateSize();

    if (typeof ResizeObserver === 'undefined') {
      return;
    }

    const observer = new ResizeObserver(updateSize);
    observer.observe(el);
    return () => observer.disconnect();
  }, []);

  useEffect(() => {
    return () => {
      if (dragResetTimerRef.current !== null) {
        window.clearTimeout(dragResetTimerRef.current);
      }
    };
  }, []);

  // Clamp viewport smoothly whenever layout dimensions or container size change.
  const effectiveViewport = useMemo(
    () => clampViewport(viewport, layout, containerSize.width, containerSize.height),
    [viewport, layout, containerSize.width, containerSize.height],
  );

  const visibleSlice = useMemo(
    () => sliceVisibleGraph(layout, effectiveViewport, containerSize.height, 8),
    [layout, effectiveViewport, containerSize.height],
  );

  const orderedMatchingOids = useMemo(() => {
    if (!matchingCommitOids) {
      return [] as string[];
    }
    return graph.nodes.filter((n) => matchingCommitOids.has(n.oid)).map((n) => n.oid);
  }, [graph.nodes, matchingCommitOids]);

  const ensureNodeVisible = useCallback(
    (positioned: PositionedGraphNode) => {
      setViewport((prev) =>
        panToNode(prev, layout, positioned, containerSize.width, containerSize.height),
      );
    },
    [layout, containerSize.width, containerSize.height],
  );

  // Focus option element after programmatic arrow-key scroll brings virtualized node into DOM.
  useEffect(() => {
    if (!pendingFocusOidRef.current) {
      return;
    }
    const targetOid = pendingFocusOidRef.current;
    const nodeEl = optionRefs.current.get(targetOid);
    if (nodeEl) {
      nodeEl.focus();
      pendingFocusOidRef.current = null;
    }
  }, [visibleSlice.nodes]);

  const handleZoomBy = useCallback(
    (delta: number) => {
      setViewport((prev) => {
        const current = clampViewport(prev, layout, containerSize.width, containerSize.height);
        return zoomAtPoint(
          current,
          layout,
          current.zoom + delta,
          containerSize.width / 2,
          containerSize.height / 2,
          containerSize.width,
          containerSize.height,
        );
      });
    },
    [layout, containerSize.width, containerSize.height],
  );

  const handleResetView = useCallback(() => {
    setViewport(INITIAL_GRAPH_VIEWPORT);
  }, []);

  const handleFitView = useCallback(() => {
    setViewport(computeFitViewport(layout, containerSize.width, containerSize.height));
  }, [layout, containerSize.width, containerSize.height]);

  const handleFocusSelected = useCallback(() => {
    if (!selectedCommitOid) {
      return;
    }
    const target = layout.nodeByOid.get(selectedCommitOid);
    if (target) {
      ensureNodeVisible(target);
    }
  }, [selectedCommitOid, layout.nodeByOid, ensureNodeVisible]);

  const handleJumpMatch = useCallback(
    (direction: 1 | -1) => {
      if (orderedMatchingOids.length === 0) {
        return;
      }
      const currentIdx = selectedCommitOid ? orderedMatchingOids.indexOf(selectedCommitOid) : -1;
      const nextIdx =
        currentIdx < 0
          ? direction > 0
            ? 0
            : orderedMatchingOids.length - 1
          : (currentIdx + direction + orderedMatchingOids.length) % orderedMatchingOids.length;
      const nextOid = orderedMatchingOids[nextIdx];
      if (!nextOid) {
        return;
      }
      onSelectCommit(nextOid);
      const positioned = layout.nodeByOid.get(nextOid);
      if (positioned) {
        ensureNodeVisible(positioned);
      }
    },
    [orderedMatchingOids, selectedCommitOid, onSelectCommit, layout.nodeByOid, ensureNodeVisible],
  );

  const handleNativeWheel = useCallback(
    (event: globalThis.WheelEvent) => {
      if (graph.isEmpty) {
        return;
      }
      const el = containerRef.current;
      if (!el) {
        return;
      }

      const rect = el.getBoundingClientRect();
      const localX = event.clientX - rect.left;
      const localY = event.clientY - rect.top;

      if (event.ctrlKey || event.metaKey) {
        event.preventDefault();
        const factor = event.deltaY < 0 ? 1.12 : 0.89;
        setViewport((prev) => {
          const current = clampViewport(prev, layout, containerSize.width, containerSize.height);
          return zoomAtPoint(
            current,
            layout,
            current.zoom * factor,
            localX,
            localY,
            containerSize.width,
            containerSize.height,
          );
        });
        return;
      }

      event.preventDefault();
      const panDeltaX = event.shiftKey ? event.deltaY : event.deltaX;
      const panDeltaY = event.shiftKey ? 0 : event.deltaY;
      setViewport((prev) => {
        const current = clampViewport(prev, layout, containerSize.width, containerSize.height);
        return clampViewport(
          {
            zoom: current.zoom,
            panX: current.panX - panDeltaX,
            panY: current.panY - panDeltaY,
          },
          layout,
          containerSize.width,
          containerSize.height,
        );
      });
    },
    [graph.isEmpty, layout, containerSize.width, containerSize.height],
  );

  // Attach a non-passive wheel listener so preventDefault() blocks browser pinch-zoom and outer scroll.
  useEffect(() => {
    const el = containerRef.current;
    if (!el) {
      return;
    }
    el.addEventListener('wheel', handleNativeWheel, { passive: false });
    return () => {
      el.removeEventListener('wheel', handleNativeWheel);
    };
  }, [handleNativeWheel]);

  function handlePointerDown(event: PointerEvent<HTMLDivElement>) {
    if (event.button !== 0 || graph.isEmpty) {
      return;
    }
    if (dragResetTimerRef.current !== null) {
      window.clearTimeout(dragResetTimerRef.current);
      dragResetTimerRef.current = null;
    }
    didDragRef.current = false;
    dragStateRef.current = {
      pointerId: event.pointerId,
      startX: event.clientX,
      startY: event.clientY,
      startPanX: effectiveViewport.panX,
      startPanY: effectiveViewport.panY,
      moved: false,
    };
  }

  function handlePointerMove(event: PointerEvent<HTMLDivElement>) {
    const drag = dragStateRef.current;
    if (!drag || drag.pointerId !== event.pointerId) {
      return;
    }
    const dx = event.clientX - drag.startX;
    const dy = event.clientY - drag.startY;
    if (!drag.moved && Math.hypot(dx, dy) > 4) {
      drag.moved = true;
      didDragRef.current = true;
      if (typeof event.currentTarget.setPointerCapture === 'function') {
        try {
          event.currentTarget.setPointerCapture(event.pointerId);
        } catch {
          // Ignore pointer capture failures in synthetic environments
        }
      }
    }
    if (!drag.moved) {
      return;
    }
    setViewport((prev) => {
      const current = clampViewport(prev, layout, containerSize.width, containerSize.height);
      return clampViewport(
        {
          zoom: current.zoom,
          panX: drag.startPanX + dx,
          panY: drag.startPanY + dy,
        },
        layout,
        containerSize.width,
        containerSize.height,
      );
    });
  }

  function handlePointerUp(event: PointerEvent<HTMLDivElement>) {
    const drag = dragStateRef.current;
    if (!drag || drag.pointerId !== event.pointerId) {
      return;
    }
    if (drag.moved && typeof event.currentTarget.releasePointerCapture === 'function') {
      try {
        event.currentTarget.releasePointerCapture(event.pointerId);
      } catch {
        // Ignore release errors when capture was not held
      }
    }
    if (drag.moved) {
      dragResetTimerRef.current = window.setTimeout(() => {
        didDragRef.current = false;
        dragResetTimerRef.current = null;
      }, 0);
    }
    dragStateRef.current = null;
  }

  function handleGraphKeyDown(event: KeyboardEvent<SVGGElement>) {
    if (layout.nodes.length === 0) {
      return;
    }

    if (event.key === '+' || event.key === '=') {
      event.preventDefault();
      handleZoomBy(ZOOM_STEP);
      return;
    }
    if (event.key === '-' || event.key === '_') {
      event.preventDefault();
      handleZoomBy(-ZOOM_STEP);
      return;
    }
    if (event.key === '0') {
      event.preventDefault();
      handleResetView();
      return;
    }

    const currentIdx = selectedCommitOid
      ? layout.nodes.findIndex((item) => item.node.oid === selectedCommitOid)
      : -1;

    let nextIdx: number | null = null;
    if (event.key === 'ArrowDown') {
      nextIdx = currentIdx < 0 ? 0 : Math.min(layout.nodes.length - 1, currentIdx + 1);
    } else if (event.key === 'ArrowUp') {
      nextIdx = currentIdx <= 0 ? 0 : currentIdx - 1;
    } else if (event.key === 'Home') {
      nextIdx = 0;
    } else if (event.key === 'End') {
      nextIdx = layout.nodes.length - 1;
    }

    if (nextIdx === null) {
      return;
    }

    event.preventDefault();
    const nextItem = layout.nodes[nextIdx];
    if (!nextItem) {
      return;
    }

    const immediateEl = optionRefs.current.get(nextItem.node.oid);
    if (immediateEl) {
      pendingFocusOidRef.current = null;
      immediateEl.focus();
    } else {
      pendingFocusOidRef.current = nextItem.node.oid;
    }
    onSelectCommit(nextItem.node.oid);
    ensureNodeVisible(nextItem);
  }

  const isFilteredClientSide = matchingCommitOids !== null;
  const zoomPercent = Math.round(effectiveViewport.zoom * 100);
  const rovingFallbackOid =
    visibleSlice.nodes.some((n) => n.node.oid === selectedCommitOid)
      ? selectedCommitOid
      : (visibleSlice.nodes[0]?.node.oid ?? null);

  return (
    <div className="graph-section">
      <div className="graph-toolbar">
        <div className="graph-summary-meta">
          <span>
            {graph.visibleCommitCount.toLocaleString()} node
            {graph.visibleCommitCount === 1 ? '' : 's'}
          </span>
          <span aria-hidden="true">·</span>
          <span>
            {graph.laneCount} lane{graph.laneCount === 1 ? '' : 's'}
          </span>
          {isFilteredClientSide ? (
            <div className="graph-match-controls">
              <span className="badge badge-head">
                {orderedMatchingOids.length} match{orderedMatchingOids.length === 1 ? '' : 'es'}
              </span>
              {orderedMatchingOids.length > 0 ? (
                <>
                  <button
                    type="button"
                    className="btn-icon"
                    aria-label="Previous matching commit"
                    onClick={() => handleJumpMatch(-1)}
                    title="Previous match"
                  >
                    <ChevronUp size={13} aria-hidden="true" />
                  </button>
                  <button
                    type="button"
                    className="btn-icon"
                    aria-label="Next matching commit"
                    onClick={() => handleJumpMatch(1)}
                    title="Next match"
                  >
                    <ChevronDown size={13} aria-hidden="true" />
                  </button>
                </>
              ) : null}
            </div>
          ) : null}
        </div>

        <div className="graph-controls" role="group" aria-label="Graph viewport controls">
          <button
            type="button"
            className="btn-icon"
            aria-label="Zoom out graph"
            title="Zoom out (-)"
            onClick={() => handleZoomBy(-ZOOM_STEP)}
            disabled={graph.isEmpty}
          >
            <ZoomOut size={14} aria-hidden="true" />
          </button>
          <span className="graph-zoom-readout" aria-label="Graph zoom level">
            {zoomPercent}%
          </span>
          <button
            type="button"
            className="btn-icon"
            aria-label="Zoom in graph"
            title="Zoom in (+)"
            onClick={() => handleZoomBy(ZOOM_STEP)}
            disabled={graph.isEmpty}
          >
            <ZoomIn size={14} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="btn-icon"
            aria-label="Fit graph to view"
            title="Fit graph"
            onClick={handleFitView}
            disabled={graph.isEmpty}
          >
            <Maximize2 size={13} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="btn-icon"
            aria-label="Center graph on selected commit"
            title="Center selected commit"
            onClick={handleFocusSelected}
            disabled={graph.isEmpty || !selectedCommitOid}
          >
            <Crosshair size={13} aria-hidden="true" />
          </button>
          <button
            type="button"
            className="btn-icon"
            aria-label="Reset graph zoom and pan"
            title="Reset view (0)"
            onClick={handleResetView}
            disabled={graph.isEmpty}
          >
            <RotateCcw size={13} aria-hidden="true" />
          </button>
        </div>
      </div>

      <div
        ref={containerRef}
        className="graph-viewport"
        data-testid="commit-graph-viewport"
        onPointerDown={handlePointerDown}
        onPointerMove={handlePointerMove}
        onPointerUp={handlePointerUp}
        onPointerCancel={handlePointerUp}
      >
        {graph.isEmpty ? (
          isListVisible ? (
            <div className="graph-empty-note">
              <span>No commits to render in the graph yet.</span>
            </div>
          ) : (
            <div className="empty-state">
              <h2>Empty Repository</h2>
              <p>
                This repository has no commits yet
                {graph.references.head.kind === 'unborn' && graph.references.head.branchName
                  ? ` (unborn branch "${graph.references.head.branchName}")`
                  : ''}
                . Create an initial commit to begin exploring history.
              </p>
            </div>
          )
        ) : isFilteredClientSide && orderedMatchingOids.length === 0 && !isListVisible ? (
          <div className="empty-state">
            <h2>No Matching Commits</h2>
            <p>Try clearing the search query or adjusting branch and merge filters.</p>
          </div>
        ) : (
          <svg
            className="graph-svg"
            width="100%"
            height="100%"
            role="group"
            aria-label={`Commit graph showing ${graph.visibleCommitCount} commits across ${graph.laneCount} lanes`}
          >
            <g
              data-testid="commit-graph-transform"
              transform={`translate(${round1(effectiveViewport.panX)}, ${round1(effectiveViewport.panY)}) scale(${effectiveViewport.zoom})`}
            >
              {/* Subtle vertical lane guides */}
              <g aria-hidden="true">
                {Array.from({ length: Math.max(1, graph.laneCount) }, (_, laneIdx) => {
                  const guideX = layout.config.paddingX + laneIdx * layout.config.laneWidth;
                  return (
                    <line
                      key={laneIdx}
                      className="graph-lane-guide"
                      x1={guideX}
                      y1={10}
                      x2={guideX}
                      y2={layout.contentHeight - 10}
                      strokeDasharray="2 4"
                    />
                  );
                })}
              </g>

              {/* Edges layer */}
              <g aria-hidden="true" data-testid="commit-graph-edges">
                {visibleSlice.edges.map((item) => {
                  const edgeMatches =
                    !matchingCommitOids ||
                    matchingCommitOids.has(item.edge.fromOid) ||
                    matchingCommitOids.has(item.edge.toOid);

                  return (
                    <g
                      key={item.id}
                      className={edgeMatches ? 'graph-edge-group' : 'graph-edge-group is-dimmed'}
                    >
                      <path
                        className="graph-edge-path"
                        d={item.d}
                        fill="none"
                        stroke={item.color}
                        strokeWidth={item.edge.isBoundary ? 1.75 : item.edge.isMergeEdge ? 2 : 2.25}
                        strokeDasharray={item.edge.isBoundary ? '4 4' : undefined}
                        strokeLinecap="round"
                      />
                      {item.edge.isBoundary ? (
                        <circle
                          className="graph-edge-boundary"
                          cx={round1(item.toX)}
                          cy={round1(item.toY)}
                          r={2.5}
                          fill="none"
                          stroke={item.color}
                          strokeWidth={1.5}
                        />
                      ) : null}
                    </g>
                  );
                })}
              </g>

              {/* Virtualized nodes & inline commit labels */}
              <g
                role="listbox"
                aria-label="Commit graph nodes"
                onKeyDown={handleGraphKeyDown}
              >
                {visibleSlice.nodes.map((item) => {
                  const { node, x, y, color, labelMetrics } = item;
                  const isSelected = node.oid === selectedCommitOid;
                  const isMatch = !matchingCommitOids || matchingCommitOids.has(node.oid);
                  const optionClassName = [
                    'graph-node-option',
                    isSelected ? 'is-selected' : '',
                    !isMatch ? 'is-dimmed' : '',
                  ]
                    .filter(Boolean)
                    .join(' ');

                  return (
                    <g
                      key={node.oid}
                      ref={(el) => {
                        if (el) {
                          optionRefs.current.set(node.oid, el);
                        } else {
                          optionRefs.current.delete(node.oid);
                        }
                      }}
                      className={optionClassName}
                      role="option"
                      aria-selected={isSelected}
                      aria-label={buildNodeAriaLabel(node)}
                      tabIndex={node.oid === rovingFallbackOid ? 0 : -1}
                      onClick={() => {
                        if (!didDragRef.current) {
                          onSelectCommit(node.oid);
                        }
                      }}
                      onKeyDown={(e) => {
                        if (e.key === 'Enter' || e.key === ' ') {
                          e.preventDefault();
                          onSelectCommit(node.oid);
                        }
                      }}
                    >
                      <title>
                        {`${node.shortOid} — ${node.summary.trim() || '(no commit message)'} (${node.authorName})`}
                      </title>

                      {/* Selection & hit target row */}
                      <rect
                        className={isSelected ? 'graph-row-rect is-selected' : 'graph-row-rect'}
                        x={8}
                        y={round1(y - layout.config.rowHeight * 0.42)}
                        width={layout.contentWidth - 16}
                        height={round1(layout.config.rowHeight * 0.84)}
                        rx={6}
                      />

                      {/* Selection or match halo */}
                      {isSelected ? (
                        <circle
                          className="graph-node-halo"
                          cx={round1(x)}
                          cy={round1(y)}
                          r={10.5}
                        />
                      ) : isFilteredClientSide && isMatch ? (
                        <circle
                          className="graph-node-match-halo"
                          cx={round1(x)}
                          cy={round1(y)}
                          r={9.5}
                          strokeDasharray="2 2"
                        />
                      ) : null}

                      {/* Main commit vertex */}
                      {node.isMerge ? (
                        <>
                          <circle
                            className="graph-node-shape"
                            cx={round1(x)}
                            cy={round1(y)}
                            r={6.8}
                            stroke={color}
                            strokeWidth={2.4}
                          />
                          <circle
                            className="graph-node-core"
                            cx={round1(x)}
                            cy={round1(y)}
                            r={2.8}
                            fill={color}
                          />
                        </>
                      ) : node.isRoot ? (
                        <>
                          <rect
                            className="graph-node-shape"
                            x={round1(x - 6)}
                            y={round1(y - 6)}
                            width={12}
                            height={12}
                            rx={3}
                            stroke={color}
                            strokeWidth={2.2}
                          />
                          <circle
                            className="graph-node-core"
                            cx={round1(x)}
                            cy={round1(y)}
                            r={2.4}
                            fill={color}
                          />
                        </>
                      ) : (
                        <circle
                          className={
                            isSelected
                              ? 'graph-node-shape is-selected-simple'
                              : 'graph-node-shape'
                          }
                          cx={round1(x)}
                          cy={round1(y)}
                          r={layout.config.nodeRadius}
                          color={color}
                          stroke={color}
                          strokeWidth={2.4}
                        />
                      )}

                      {/* Visual commit metadata along row */}
                      <g aria-hidden="true">
                        <text
                          className="graph-node-oid"
                          x={layout.labelStartX}
                          y={round1(y + 4)}
                        >
                          {node.shortOid}
                        </text>

                        {labelMetrics.pills.map((pill) => {
                          const style = decorationStyle(pill.decoration);
                          return (
                            <g key={pill.decoration.fullName}>
                              <rect
                                className="graph-pill-bg"
                                x={pill.x}
                                y={round1(y - 10)}
                                width={pill.width}
                                height={20}
                                rx={9}
                                fill={style.bg}
                                stroke={style.border}
                                strokeWidth={1}
                              />
                              <text
                                className="graph-pill-text"
                                x={pill.x + 8}
                                y={round1(y + 3.5)}
                                fill={style.text}
                              >
                                {pill.textShown}
                              </text>
                            </g>
                          );
                        })}

                        {labelMetrics.extraDecorations > 0 ? (
                          <g>
                            <rect
                              className="graph-extra-bg"
                              x={labelMetrics.extraBadgeX}
                              y={round1(y - 10)}
                              width={labelMetrics.extraBadgeWidth}
                              height={20}
                              rx={9}
                            />
                            <text
                              className="graph-extra-text"
                              x={labelMetrics.extraBadgeX + 6}
                              y={round1(y + 3.5)}
                            >
                              +{labelMetrics.extraDecorations}
                            </text>
                          </g>
                        ) : null}

                        <text
                          className="graph-node-summary"
                          x={labelMetrics.summaryStartX}
                          y={round1(y + 4)}
                        >
                          {labelMetrics.summaryText}
                        </text>
                      </g>
                    </g>
                  );
                })}
              </g>
            </g>
          </svg>
        )}
      </div>
    </div>
  );
});
