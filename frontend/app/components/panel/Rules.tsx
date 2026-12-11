import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import type { HouseRule, Table } from "@myte/shared/types/core"
import Panel from "~/components/container/Panel"

type HouseRuleRow = Table<HouseRule>[number]

type HouseRulesProps = {
    houseRules: HouseRuleRow[];
};

export default function Rules({houseRules}: HouseRulesProps) {
    const [open, setOpen] = useState(true)

    return (
        <Panel
            title="House Rules"
            icon="/icons/rules.svg"
            className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent"
            action={
                <button
                    type="button"
                    onClick={() => setOpen((value) => !value)}
                    aria-label={`${open ? "Collapse" : "Expand"} skills and abilities`}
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
                    {houseRules.map((rule) => (
                        <div key={rule.id}>
                            <div className="ml-8">{rule.name.base}</div>
                            <div className="text-xs ml-16">
                                {rule.instructions ? (
                                    <p>
                                        {rule.instructions}
                                    </p>
                                ) : null}
                            </div>
                        </div>
                    )
                    )}
                </div>

                </div>
        </Panel>

    )
}