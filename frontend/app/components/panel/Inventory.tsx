import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import Panel from "~/components/container/Panel"
import Tooltip from "../tooltip/Tooltip"

type InventoryItem = {
  name: string;
  quantity: number;
  variant: "description" | "item";
  description?: string;
  type?: string;
  damage?: string;
  range?: string;
};

const inventory: InventoryItem[] = [
  {
    name: "Kyber Crystal Fragments",
    variant: "description",
    description: "If a kyber crystal cracks or breaks, it becomes extremely unstable.",
    quantity: 4,
  },
  {
    name: "Lightsaber",
    variant: "item",
    type: "Weapon",
    damage: "2d6",
    range: "Melee",
    quantity: 1,
  },
  { 
    name: "Jedi Utility Belt",
    variant: "description",
    description: "If a kyber crystal cracks or breaks, it becomes extremely unstable.", 
    quantity: 1 },
  { 
    name: "Comlink", 
    variant: "description", 
    description: "If a kyber crystal cracks or breaks, it becomes extremely unstable.",
    quantity: 1 },
  { 
    name: "Medpacs", 
    variant: "description", 
    description: "If a kyber crystal cracks or breaks, it becomes extremely unstable.",
    quantity: 7 },
  { 
    name: "Nutrient Capsules", 
    variant: "description", 
    description: "If a kyber crystal cracks or breaks, it becomes extremely unstable.",
    quantity: 20 },
]

export default function Inventory() {
  const [open, setOpen] = useState(true)

  return (
    <Panel
      title="Inventory"
      description="This is what your character has in their pockets"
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
                {item.variant === "description" ? (
                  <Tooltip
                    position="right"
                    variant="description"
                    title={item.name}
                    description={item.description}
                  >
                    <p className="min-w-0 wrap-break-word text-muted-foreground">
                      {item.name}
                    </p>
                  </Tooltip>
                ) : (
                  <Tooltip
                    position="right"
                    variant="item"
                    title={item.name}
                    description={item.description ?? ""}
                    type={item.type}
                    damage={item.damage}
                    range={item.range}
                  >
                    <p className="min-w-0 wrap-break-word text-muted-foreground">
                      {item.name}
                    </p>
                  </Tooltip>
                )}
                <span className="text-sm text-muted-foreground">x{item.quantity}</span>
              </div>
            ))}
          </div>
        </div>
      </div>
    </Panel>
  )
}
