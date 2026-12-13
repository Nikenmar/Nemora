import {
  type CSSProperties,
  type ReactNode,
  forwardRef,
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState
} from 'react';
import { Virtuoso, type Components, type VirtuosoHandle } from 'react-virtuoso';
import { AppUpdateContext } from '../contexts/AppUpdateContext';

type CommonProps = {
  fixedItemHeight: number;
  scrollTopOffset?: number;
  // eslint-disable-next-line @typescript-eslint/no-explicit-any
  scrollerRef?: any;
  useWindowScroll?: boolean;
  style?: CSSProperties;
  noRangeUpdates?: boolean;
  /** Fires immediately when the visible item range changes (never delayed by scroll persistence). */
  onRangeChanged?: (range: { startIndex: number; endIndex: number }) => void;
};

type ArrayProps<T extends object> = CommonProps & {
  data: T[];
  totalCount?: never;
  itemContent: (index: number, item: T) => ReactNode;
  components?: Components<T>;
};

type CountProps = CommonProps & {
  totalCount: number;
  data?: never;
  itemContent: (index: number) => ReactNode;
  components?: Components<unknown>;
};

type Props<T extends object> = ArrayProps<T> | CountProps;

const List = <T extends object>(props: Props<T>, ref: React.ForwardedRef<VirtuosoHandle>) => {
  const { updateCurrentlyActivePageData } = useContext(AppUpdateContext);
  const scrollTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  // Cancel any pending scroll-offset write on unmount so leaving a page never overwrites the next page's offset.
  useEffect(
    () => () => {
      if (scrollTimerRef.current !== null) {
        clearTimeout(scrollTimerRef.current);
        scrollTimerRef.current = null;
      }
    },
    []
  );

  const {
    fixedItemHeight,
    scrollTopOffset,
    components = {},
    scrollerRef,
    useWindowScroll = false,
    style,
    noRangeUpdates = false,
    onRangeChanged
  } = props;

  const itemCount = props.data !== undefined ? props.data.length : props.totalCount;

  // Busy from having items to the first frame that draws them: Virtuoso draws nothing until a
  // ResizeObserver has measured its viewport, so a list with its count known stands empty for a
  // frame or more (~120 ms while the app starts). The window's first reveal waits on this
  // (other/firstContent.ts) instead of showing a header over an empty list.
  const [drawn, setDrawn] = useState(false);
  const drawnRef = useRef(false);
  const handleItemsRendered = useCallback((items: unknown[]) => {
    if (drawnRef.current || items.length === 0) return;
    drawnRef.current = true;
    setDrawn(true);
  }, []);
  const busy = itemCount > 0 && !drawn;
  const clampedInitialIndex =
    itemCount > 0 ? Math.min(Math.max(0, scrollTopOffset ?? 0), itemCount - 1) : 0;

  const handleRangeChanged = (range: { startIndex: number; endIndex: number }) => {
    onRangeChanged?.(range);
    if (!noRangeUpdates) {
      if (scrollTimerRef.current !== null) clearTimeout(scrollTimerRef.current);
      scrollTimerRef.current = setTimeout(() => {
        scrollTimerRef.current = null;
        updateCurrentlyActivePageData((currentPageData) => ({
          ...currentPageData,
          scrollTopOffset: range.startIndex <= 5 ? 0 : range.startIndex + 5
        }));
      }, 500);
    }
  };

  const containerStyle = useWindowScroll
    ? { ...style }
    : {
        width: '100%',
        height: '100%',
        ...style
      };

  const increaseViewportBy = {
    top: fixedItemHeight * 5, // to overscan 5 elements
    bottom: fixedItemHeight * 5 // to overscan 5 elements
  };

  if (props.data !== undefined) {
    return (
      <Virtuoso
        style={containerStyle}
        data={props.data}
        overscan={(fixedItemHeight || 0) * 5}
        useWindowScroll={useWindowScroll}
        atBottomThreshold={20}
        fixedItemHeight={fixedItemHeight}
        components={components as Components<T>}
        ref={ref}
        initialTopMostItemIndex={{ index: clampedInitialIndex }}
        scrollerRef={scrollerRef}
        increaseViewportBy={increaseViewportBy}
        rangeChanged={handleRangeChanged}
        itemsRendered={handleItemsRendered}
        aria-busy={busy || undefined}
        itemContent={props.itemContent}
      />
    );
  }

  return (
    <Virtuoso
      style={containerStyle}
      totalCount={props.totalCount}
      overscan={(fixedItemHeight || 0) * 5}
      useWindowScroll={useWindowScroll}
      atBottomThreshold={20}
      fixedItemHeight={fixedItemHeight}
      components={components as Components<unknown>}
      ref={ref}
      initialTopMostItemIndex={{ index: clampedInitialIndex }}
      scrollerRef={scrollerRef}
      increaseViewportBy={increaseViewportBy}
      rangeChanged={handleRangeChanged}
      itemsRendered={handleItemsRendered}
      aria-busy={busy || undefined}
      itemContent={(index) => props.itemContent(index)}
    />
  );
};

const VirtualizedList = forwardRef(List) as <T extends object = object>(
  props: Props<T> & { ref?: React.ForwardedRef<VirtuosoHandle> }
) => ReturnType<typeof List>;

export default VirtualizedList;
