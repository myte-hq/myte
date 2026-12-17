import { useState } from "react"
import { FiChevronRight } from "react-icons/fi"
import type { Region, Location, Character, Table, WorldGraph } from "@myte/shared/types/core"
import Panel from "~/components/container/Panel"
import ExpandableText from "./ExpandableText"

type RegionRow = Table<Region>[number]
type LocationRow = Table<Location>[number]
type CharacterRow = Table<Character>[number]

type LocationWithCharacters = {
    location: LocationRow
    characters: CharacterRow[]
}

type RegionWithLocations = {
    region: RegionRow
    locations: LocationWithCharacters[]
}

type RegionProps = {
    regions: RegionRow[];
    locations: LocationRow[];
    characters: CharacterRow[];
    location_map: WorldGraph["location_map"];
    character_placement: WorldGraph["character_placement"];
};

export default function Regions({regions, locations, characters, location_map, character_placement}: RegionProps ) {
    const [open, setOpen] = useState(true)
    const [openRegionIds, setOpenRegionIds] = useState<Set<string>>(() => new Set())
    const [openLocationIds, setOpenLocationIds] = useState<Set<string>>(() => new Set())

    const regionsArray: RegionWithLocations[] = []

for (const region of regions) {
    const regionLocations: LocationWithCharacters[] = []

    for (const location of locations) {
        const belongsToRegion = location_map.table.links.some(
            ({ src, dst }) => src === location.id && dst === region.id
        )

        if (!belongsToRegion) continue

        const locationCharacters = character_placement.table.links
            .filter(({ dst }) => dst === location.id)
            .map(({ src }) => characters.find(({ id }) => id === src))
            .filter(
                (character): character is CharacterRow =>
                    character !== undefined
            )

        regionLocations.push({
            location,
            characters: locationCharacters,
        })
    }

    regionsArray.push({
        region,
        locations: regionLocations,
    })
}

    return (
        <Panel
            title="Regions"
            icon="/icons/regions.svg"
            className="flex-none overflow-hidden rounded-2xl border-2 border-border-panel bg-transparent"
            action={
                <button
                    type="button"
                    onClick={() => setOpen((value) => !value)}
                    aria-label={`${open ? "Collapse" : "Expand"} regions`}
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
                    {regionsArray.map(({ region, locations: regionLocations }) => {
                        const regionOpen = openRegionIds.has(region.id)
                        
                        return (
                        <div key={region.id} className="my-1 duration-200 ease-in-out">
                            <Panel
                                key={region.id}
                                title={region.name.base}
                                icon="/icons/region.svg"
                                className="flex-none overflow-hidden bg-transparent border-none"
                                action={
                                    <button
                                        type="button"
                                        aria-expanded={regionOpen}
                                        aria-label={`${regionOpen ? "Collapse" : "Expand"} ${region.name.base}`}
                                        onClick={() => {
                                            setOpenRegionIds((current) => {
                                                const next = new Set(current)
                                                if (next.has(region.id)) next.delete(region.id)
                                                else next.add(region.id)
                                                return next
                                            })
                                        }}
                                        >
                                        <FiChevronRight
                                            aria-hidden="true"
                                            size={24}
                                            className={`text-border-panel transition-transform duration-200 cursor-pointer ${regionOpen ? "rotate-90" : ""}`}
                                        />
                                    </button>
                                }
                            >
                            {regionOpen && (
                            <div className="ml-8 duration-200 ease-in-out">
                                <ExpandableText>
                                    <>
                                        {region.visual && <p className="text-xs text-white"><span className="underline color-border-panel">Visual:</span> {region.visual}</p>}
                                    </>
                                </ExpandableText>
                                {regionLocations.map(({location, characters}) => {
                                    const locationOpen = openLocationIds.has(location.id)
                    
                                    return (
                                    <div key={location.id} className="my-1">
                                        <Panel
                                            key={location.id}
                                            title={location.name.base}
                                            icon="/icons/lokation.svg"
                                            className="flex-none overflow-hidden bg-transparent border-none"
                                            action={
                                                <button
                                                    type="button"
                                                    aria-expanded={locationOpen}
                                                    aria-label={`${locationOpen ? "Collapse" : "Expand"} ${location.name.base}`}
                                                    onClick={() => {
                                                        setOpenLocationIds((current) => {
                                                            const next = new Set(current)
                                                            if (next.has(location.id)) next.delete(location.id)
                                                            else next.add(location.id)
                                                            return next
                                                        })
                                                    }}
                                                    >
                                                    <FiChevronRight
                                                        aria-hidden="true"
                                                        size={24}
                                                        className={`text-border-panel transition-transform duration-200 cursor-pointer ${locationOpen ? "rotate-90" : ""}`}
                                                    />
                                                </button>
                                            }
                                        >
                                        {locationOpen && (
                                            <div className="ml-8">
                                                <ExpandableText>
                                                    <>
                                                        {location.visual && <p className="text-xs text-white"><span className="underline color-border-panel">Visual:</span> {location.visual}</p>}
                                                    </>
                                                </ExpandableText>
                                                {characters.map((character) => (
                                                    <div key={character.id} className="my-1">
                                                        <div className="flex gap-1 ml-8 items-center">
                                                            <img src="/icons/karakter.svg" alt="" className="h-fit w-fit"/>
                                                            <div className="font-bold">{character.name.base}</div>
                                                        </div>
                                                        <div className="ml-8">
                                                        <ExpandableText>
                                                            {character.visual && <p className="text-xs text-white"><span className="underline color-border-panel">Visual:</span> {character.visual}</p>}
                                                        </ExpandableText>
                                                        </div>
                                                    </div>
                                                ))}
                                            </div>
                                        )}
                                        </Panel>
                                    </div>
                                    )
                                })}
                            </div>
                            )}
                            </Panel>
                        </div>
                        )    
                    })}
                </div>
            </div>
        </Panel>
    )
}