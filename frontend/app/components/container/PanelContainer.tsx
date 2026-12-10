import { FiChevronLeft, FiChevronRight } from "react-icons/fi"

type Props = {
  side: "left" | "right"
  open: boolean
  onToggle: () => void
  className?: string
  children: React.ReactNode
}

export default function PanelContainer({ side, open, onToggle, className, children }: Props) {
  const isLeft = side === "left"

  return (
    <aside
      className={[
        "relative flex min-h-0 min-w-0 shrink-0 overflow-hidden lg:h-full",
        "transition-[width,opacity] duration-300 ease-in-out",
        open ? "lg:w-1/4 lg:opacity-100" : "lg:w-[5%] lg:opacity-100",
        "max-lg:h-auto max-lg:w-full",
        className,
      ]
        .filter(Boolean)
        .join(" ")}
    >
      <div
        className={[
          "flex min-h-0 w-full flex-col gap-3 overflow-x-hidden bg-panel p-2 sm:p-3 lg:gap-4 scrollbar-gutter-stable lg:overflow-y-auto",
          isLeft
            ? "rounded-r-2xl border-y-[3px] border-r-[3px] border-border-secondary"
            : "rounded-l-2xl border-y-[3px] border-l-[3px] border-border-secondary",
          !open && "pointer-events-none opacity-0",
          "transition-opacity duration-200",
        ].join(" ")}
      >
        {children}
      </div>

      <button
        type="button"
        onClick={onToggle}
        aria-label={`${open ? "Hide" : "Show"} ${side} panels`}
        aria-expanded={open}
        className={[
          "absolute top-0 z-10 hidden size-12 cursor-pointer items-center justify-center bg-transparent text-3xl hover:bg-transparent hover:text-primary lg:flex lg:size-14 lg:text-4xl",
          !open && "text-primary-foreground",
          isLeft ? "right-0" : "left-0",
        ].join(" ")}
      >
        {isLeft ? (
          open ? (
            <FiChevronLeft aria-hidden="true" />
          ) : (
            <FiChevronRight aria-hidden="true" />
          )
        ) : open ? (
          <FiChevronRight aria-hidden="true" />
        ) : (
          <FiChevronLeft aria-hidden="true" />
        )}
      </button>
    </aside>
  )
}
