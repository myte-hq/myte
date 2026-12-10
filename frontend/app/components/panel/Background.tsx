import { FiChevronRight } from "react-icons/fi"
import { useState } from "react"
import Panel from "~/components/container/Panel"

export default function Background() {
  const [open, setOpen] = useState(true)

  return (
    <Panel className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent">
      <div className="flex items-center justify-between">
        <div className="flex items-center gap-2">
          <img src="/icons/background.png" alt="" className="panel-icon size-6 object-contain" />
          <h2 className="font-serif text-xl">Background</h2>
        </div>

        <button
          type="button"
          onClick={() => setOpen((value) => !value)}
          aria-label={`${open ? "Collapse" : "Expand"} background`}
          aria-expanded={open}
        >
          <FiChevronRight
            aria-hidden="true"
            size={24}
            className={`text-border-panel transition-transform duration-200 cursor-pointer ${open ? "rotate-90" : ""}`}
          />
        </button>
      </div>

      <div
        className={`grid transition-[grid-template-rows] duration-200 ease-in-out ${
          open ? "grid-rows-[1fr]" : "grid-rows-[0fr]"
        }`}
      >
        <div className="min-h-0 overflow-hidden">
          <div className="my-3 h-px w-full bg-current opacity-20" />

          <p className="font-serif text-base leading-relaxed text-muted-foreground">
            Raised in the Jedi Order, she became a capable but independent Padawan. After losing her
            master during a dangerous mission, she now travels the galaxy seeking purpose,
            knowledge, and balance.
          </p>
        </div>
      </div>
    </Panel>
  )
}
