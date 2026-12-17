import { useEffect, useLayoutEffect, useRef } from "react"
import { twMerge } from "tailwind-merge"
import Tooltip from "~/components/tooltip/Tooltip"


type Props = {
  title?: string
  description?: string;
  icon?: string
  action?: React.ReactNode
  attribute?: React.ReactNode
  className?: string
  bodyClassName?: string
  scrollable?: boolean
  stickToBottom?: boolean
  children?: React.ReactNode
}

export default function Panel({
  title,
  description,
  icon,
  action,
  attribute,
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
    const obs = new IntersectionObserver(([entry]) => (pinnedRef.current = entry.isIntersecting))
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
        "min-w-0 min-h-0 bg-card sm:p-3 lg:p-3 rounded-2xl bg-transcript border-border-secondary border-[3px] flex-shrink-0",
        hasScroller && "flex flex-col",
        className,
      )}
    >
      {title ? (
        <div className="flex items-center justify-between gap-3">
          <Tooltip position="right" variant="info" description={description}>
            <div className={`flex min-w-0 items-center gap-2 ${description ? "cursor-help" : "curser-default"}`}>
              {icon ? <img src={icon} alt="" className="panel-icon size-6 object-contain" /> : null}
              <h3 className="min-w-0 font-medium text-l">{title}</h3>
            </div>
          </Tooltip>
          <div className="ml-auto">{attribute}</div>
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
  )
}
