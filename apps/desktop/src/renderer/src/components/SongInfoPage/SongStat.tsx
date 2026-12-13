import { type ReactElement, memo, useRef } from 'react';
import { useCountUp } from '../../other/motion';

interface SongStatProp {
  title: string;
  value: number | string | ReactElement;
  className?: string;
}

const SongStat = memo((props: SongStatProp) => {
  const { title, value, className = '' } = props;
  const valueRef = useRef<HTMLDivElement>(null);
  const counted = useCountUp(typeof value === 'object' ? '' : value, valueRef);

  return (
    <div
      className={`stat appear-from-bottom flex min-h-24 w-60 flex-col items-center justify-center gap-1 self-stretch rounded-lg bg-surface-2/70 px-3 py-2 text-center text-ink backdrop-blur-md ${className}`}
    >
      <div
        ref={valueRef}
        className="stat-value flex items-center justify-center whitespace-nowrap text-4xl font-semibold leading-none tabular-nums"
      >
        {typeof value === 'object' ? value : counted}
      </div>
      <div className="stat-description max-w-full text-balance break-words text-body font-medium text-ink-dim">{title}</div>
    </div>
  );
});

SongStat.displayName = 'SongStat';
export default SongStat;
