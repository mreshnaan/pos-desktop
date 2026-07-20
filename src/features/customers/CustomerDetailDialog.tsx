import type { CustomerDoc } from "@/data/schemas";
import type { WithId } from "@/data/repositories/helpers";
import { Dialog, DialogContent, DialogHeader, DialogTitle } from "@/components/ui/dialog";
import { Tabs, TabsContent, TabsList, TabsTrigger } from "@/components/ui/tabs";
import { MoneyText } from "@/ui/money";
import { StatementTab } from "./StatementTab";

export function CustomerDetailDialog({
  open,
  onClose,
  customer,
}: {
  open: boolean;
  onClose: () => void;
  customer: WithId<CustomerDoc> | null;
}) {
  if (!customer) return null;
  return (
    <Dialog open={open} onOpenChange={(o) => !o && onClose()}>
      <DialogContent className="max-w-xl">
        <DialogHeader>
          <DialogTitle>{customer.name}</DialogTitle>
        </DialogHeader>
        <Tabs defaultValue="details">
          <TabsList>
            <TabsTrigger value="details">Details</TabsTrigger>
            <TabsTrigger value="statement">Statement</TabsTrigger>
          </TabsList>
          <TabsContent value="details" className="space-y-1 text-sm">
            <p>Phone: {customer.phone}</p>
            <p>Type: {customer.type}</p>
            <p>Address: {customer.address ?? "—"}</p>
            <p className="font-semibold">
              Due: <MoneyText cents={customer.balanceCents} />
            </p>
          </TabsContent>
          <TabsContent value="statement">
            <StatementTab customerId={customer.id} />
          </TabsContent>
        </Tabs>
      </DialogContent>
    </Dialog>
  );
}
