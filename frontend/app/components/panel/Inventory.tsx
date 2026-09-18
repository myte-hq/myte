import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import Panel from "~/components/container/Panel"

const inventory = [
  { name: "Kyber Crystal Fragments", quantity: 4 },
  { name: "Lightsaber", quantity: 1 },
  { name: "Jedi Utility Belt", quantity: 1 },
  { name: "Comlink", quantity: 1 },
  { name: "Medpacs", quantity: 7 },
  { name: "Nutrient Capsules", quantity: 20 },
]

export default function Inventory() {
  const [open, setOpen] = useState(true)

  return (
    <Panel
      title="Inventory"
      icon="/icons/inventory.png"
      className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent"
      action={
        <button
          type="button"
          onClick={() => setOpen((value) => !value)}
          aria-label={`${open ? "Collapse" : "Expand"} inventory`}
          aria-expanded={open}
        >
          <FiChevronRight
            aria-hidden="true"
            size={24}
            className={`text-border-panel transition-transform duration-200 ${open ? "rotate-180" : ""}`}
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
          <div className="flex flex-col">
            {inventory.map((item) => (
              <div key={item.name} className="flex min-w-0 items-center justify-between gap-3 py-1">
                <p className="min-w-0 wrap-break-word text-muted-foreground">{item.name}</p>
                <span className="text-sm text-muted-foreground">x{item.quantity}</span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </Panel>
  )
}
