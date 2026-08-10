import { useEffect, useState, type ReactNode } from "react";
import { useQuery } from "@tanstack/react-query";
import { Button } from "@/components/ui/button";
import {
  Command,
  CommandEmpty,
  CommandInput,
  CommandItem,
  CommandList,
} from "@/components/ui/command";
import { Popover, PopoverContent, PopoverTrigger } from "@/components/ui/popover";
import { useDebounced } from "./useDebounced";

export function SearchCombobox<T extends { id: string }>({
  value,
  onSelect,
  search,
  getLabel,
  renderOption,
  placeholder = "Search…",
  allowClear,
}: {
  value: T | null;
  onSelect: (v: T | null) => void;
  search: (prefix: string) => Promise<T[]>;
  getLabel: (v: T) => string;
  renderOption?: (v: T) => ReactNode;
  placeholder?: string;
  allowClear?: boolean;
}) {
  const [open, setOpen] = useState(false);
  const [term, setTerm] = useState("");
  const debounced = useDebounced(term);
  const render = renderOption ?? getLabel;

  const { data: options = [], isFetching } = useQuery({
    queryKey: ["combobox", placeholder, debounced],
    queryFn: () => search(debounced),
    enabled: open, // fetch only while open; "" prefix = first page
  });

  useEffect(() => {
    if (!open) setTerm("");
  }, [open]);

  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger asChild>
        <Button variant="outline" role="combobox" className="w-full justify-between font-normal">
          {value ? getLabel(value) : placeholder}
        </Button>
      </PopoverTrigger>
      <PopoverContent className="w-[--radix-popover-trigger-width] p-0">
        <Command shouldFilter={false}>
          <CommandInput placeholder={placeholder} value={term} onValueChange={setTerm} />
          <CommandList>
            <CommandEmpty>{isFetching ? "Searching…" : "No results"}</CommandEmpty>
            {allowClear && value && (
              <CommandItem
                onSelect={() => {
                  onSelect(null);
                  setOpen(false);
                }}
              >
                — Clear —
              </CommandItem>
            )}
            {options.map((o) => (
              <CommandItem
                key={o.id}
                value={o.id}
                onSelect={() => {
                  onSelect(o);
                  setOpen(false);
                }}
              >
                {render(o)}
              </CommandItem>
            ))}
          </CommandList>
        </Command>
      </PopoverContent>
    </Popover>
  );
}
