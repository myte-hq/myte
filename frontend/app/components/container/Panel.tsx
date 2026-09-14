import { useEffect, useLayoutEffect, useRef } from "react";
import { twMerge } from "tailwind-merge";

type Props = {
  title?: string;
  action?: React.ReactNode;
  className?: string;
  bodyClassName?: string;
  scrollable?: boolean,
  stickToBottom?: boolean,
  children?: React.ReactNode;
}


export default function Panel({
  title,
  action,
  className,
  bodyClassName,
  scrollable,
  stickToBottom,
  children,
}: Props) {
  const sentinelRef = useRef<HTMLDivElement | null>(null)
  const pinnedRef = useRef(true)

  const hasScroller = scrollable || stickToBottom

  useEffect(() => {
    if (!stickToBottom) return
    const el = sentinelRef.current
    if (!el) return
    const obs = new IntersectionObserver(
      ([entry]) => (pinnedRef.current = entry.isIntersecting)
    )
    obs.observe(el)
    return () => obs.disconnect()
  }, [stickToBottom])

  useLayoutEffect(() => {
    if (stickToBottom && pinnedRef.current) {
      sentinelRef.current?.scrollIntoView({ block: "nearest" })
    }
  })

  return (
    <section
      className={twMerge(
        "min-w-0 min-h-0 bg-card p-4",
        hasScroller && "flex flex-col",
        className
      )}

    >
      {title ? (
        <div className="flex items-center justify-between">
          <h3 className="font-medium text-l">{title}</h3>
          {action}
        </div>
      ) : null}

      {hasScroller ? (
        <div className={twMerge("flex-1 min-h-0 overflow-y-auto", bodyClassName)}>
          {children}
          {stickToBottom && <div ref={sentinelRef} className="h-6 shrink-0" />}
        </div>
      ) : (
        children
      )}
    </section>
  );
}
