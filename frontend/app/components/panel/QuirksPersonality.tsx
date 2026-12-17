import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import Panel from "~/components/container/Panel"

const traits = ["Dry Humor", "Questions the council", "Calm", "Protect the weak", "Troubled"]

export default function QuirksTraits() {
  const [open, setOpen] = useState(true)

  return (
    <Panel
      title="Quirks and Traits"
      icon="/icons/traits.png"
      className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent"
      action={
        <button
          type="button"
          onClick={() => setOpen((value) => !value)}
          aria-label={`${open ? "Collapse" : "Expand"} quirks and traits`}
          aria-expanded={open}
        >
          <FiChevronRight
            aria-hidden="true"
            size={24}
            className={`text-border-panel transition-transform duration-200 cursor-pointer ${open ? "rotate-90" : ""}`}
          />
        </button>
      }
    >
      <div
        className={`grid transition-[grid-template-rows] duration-200 ease-in-out ${
          open ? "grid-rows-[1fr]" : "grid-rows-[0fr]"
        }`}
      >
        <div className="min-h-0 overflow-hidden">
          <div className="flex flex-wrap gap-3 mt-2">
            {traits.map((trait) => (
              <span
                key={trait}
                className="
                  rounded-full
                  bg-[#D2EBD2]
                  px-3
                  font-serif
                  text-base
                  text-black
                "
              >
                {trait}
              </span>
            ))}
          </div>
        </div>
      </div>
    </Panel>
  )
}
