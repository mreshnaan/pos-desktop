import type { ColumnDef } from "@tanstack/react-table";
import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Button } from "@/components/ui/button";
import { MoneyText } from "@/ui/money";

export function buildCustomerColumns(opts: {
  onView: (r: WithId<CustomerDoc>) => void;
  onEdit: (r: WithId<CustomerDoc>) => void;
  onReceivePayment: (r: WithId<CustomerDoc>) => void;
}): ColumnDef<WithId<CustomerDoc>, any>[] {
  return [
    { accessorKey: "name", header: "Name" },
    { accessorKey: "phone", header: "Phone" },
    {
      accessorKey: "type",
      header: "Type",
      cell: ({ getValue }) => (
        <span className="capitalize">{getValue<string>()}</span>
      ),
    },
    {
      accessorKey: "balanceCents",
      header: "Due",
      cell: ({ getValue }) => {
        const cents = getValue<number>();
        return (
          <span className={cents > 0 ? "font-medium text-destructive" : undefined}>
            <MoneyText cents={cents} />
          </span>
        );
      },
    },
    {
      id: "actions",
      header: "",
      cell: ({ row }) => (
        <div className="space-x-1 text-right">
          <Button size="sm" variant="outline" onClick={() => opts.onView(row.original)}>
            View
          </Button>
          <Button size="sm" variant="outline" onClick={() => opts.onEdit(row.original)}>
            Edit
          </Button>
          <Button size="sm" variant="outline" onClick={() => opts.onReceivePayment(row.original)}>
            Receive payment
          </Button>
        </div>
      ),
    },
  ];
}
