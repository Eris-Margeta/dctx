------------------------ MODULE EvidenceLifecycle ------------------------
EXTENDS Naturals, FiniteSets
\* MODELS: crates/dctx/src/evidence/domain/delivery.rs:ReceiverLedger.can_reference at ad19ed81c0e7ea5f205c20f4690c51544c63c7c4

CONSTANT Mutation
Roots == {"a", "b"}
Versions == 0..2
Gen == Roots \X Versions
Cap == 4
None == "none"
NoLease == <<None, 0>>
EmptyWriter == [phase |-> "idle", root |-> None, lost |-> FALSE]
EmptyReceipt ==
    [stage |-> "empty", root |-> None, version |-> 0, epoch |-> 0,
     proof |-> FALSE, expired |-> FALSE]

VARIABLES head, cursor, stored, writer, reserved, lease,
          permitted, epoch, receipt, offerUsed, stalePublish,
          unauthorizedUse, unprovedReference

vars == <<head, cursor, stored, writer, reserved, lease,
          permitted, epoch, receipt, offerUsed, stalePublish,
          unauthorizedUse, unprovedReference>>

Init ==
    /\ head = [r \in Roots |-> 0]
    /\ cursor = head
    /\ stored = Roots \X {0}
    /\ writer = EmptyWriter
    /\ reserved = 0
    /\ lease = NoLease
    /\ permitted = Roots
    /\ epoch = [r \in Roots |-> 0]
    /\ receipt = EmptyReceipt
    /\ offerUsed = FALSE
    /\ stalePublish = FALSE
    /\ unauthorizedUse = FALSE
    /\ unprovedReference = FALSE

StartWriter(r) ==
    /\ r = "a"
    /\ writer.phase = "idle"
    /\ head[r] = 0
    /\ Cardinality(stored) + reserved < Cap
    /\ writer' = [phase |-> "reserved", root |-> r, lost |-> FALSE]
    /\ reserved' = IF Mutation = "unreserved" THEN 0 ELSE 1
    /\ UNCHANGED <<head, cursor, stored, lease, permitted, epoch,
                    receipt, offerUsed, stalePublish, unauthorizedUse,
                    unprovedReference>>

Stage ==
    /\ writer.phase = "reserved"
    /\ writer' = [writer EXCEPT !.phase = "staged"]
    /\ UNCHANGED <<head, cursor, stored, reserved, lease, permitted,
                    epoch, receipt, offerUsed, stalePublish, unauthorizedUse,
                    unprovedReference>>

CompetingPublish(r) ==
    /\ head[r] = 0
    /\ Cardinality(stored) + reserved < Cap
    /\ stored' = stored \cup {<<r, 1>>}
    /\ head' = [head EXCEPT ![r] = 1]
    /\ cursor' = head'
    /\ UNCHANGED <<writer, reserved, lease, permitted, epoch, receipt,
                    offerUsed, stalePublish, unauthorizedUse, unprovedReference>>

LoseChange ==
    /\ writer.phase \in {"reserved", "staged"}
    /\ ~writer.lost
    /\ writer' = [writer EXCEPT !.lost = TRUE]
    /\ UNCHANGED <<head, cursor, stored, reserved, lease, permitted,
                    epoch, receipt, offerUsed, stalePublish, unauthorizedUse,
                    unprovedReference>>

Fresh == IF writer.root \in Roots THEN head[writer.root] = 0 /\ ~writer.lost ELSE FALSE
Publish ==
    /\ writer.phase = "staged" \/ (Mutation = "pointer_first" /\ writer.phase = "reserved")
    /\ head[writer.root] = 0 \/ Mutation = "stale_writer"
    /\ ~writer.lost \/ Mutation = "ignore_lost_change"
    /\ head' = [head EXCEPT ![writer.root] = 2]
    /\ cursor' = IF Mutation = "split_cursor" THEN cursor ELSE head'
    /\ stored' = IF writer.phase = "reserved" THEN stored ELSE stored \cup {<<writer.root, 2>>}
    /\ stalePublish' = (stalePublish \/ ~Fresh)
    /\ reserved' = 0
    /\ writer' = [writer EXCEPT !.phase = "closed"]
    /\ UNCHANGED <<lease, permitted, epoch, receipt, offerUsed,
                    unauthorizedUse, unprovedReference>>

Crash ==
    /\ writer.phase \in {"reserved", "staged"}
    /\ writer' = [writer EXCEPT !.phase = "crashed"]
    /\ UNCHANGED <<head, cursor, stored, reserved, lease, permitted,
                    epoch, receipt, offerUsed, stalePublish, unauthorizedUse,
                    unprovedReference>>

MustRecover ==
    writer.phase = "crashed" \/
        (writer.phase \in {"reserved", "staged"} /\ ~Fresh)

Recover ==
    /\ MustRecover
    /\ Mutation # "stuck_recovery"
    /\ writer' = [writer EXCEPT !.phase = "closed"]
    /\ reserved' = 0
    /\ UNCHANGED <<head, cursor, stored, lease, permitted, epoch,
                    receipt, offerUsed, stalePublish, unauthorizedUse,
                    unprovedReference>>

Acquire(r) ==
    /\ lease = NoLease
    /\ <<r, head[r]>> \in stored
    /\ lease' = <<r, head[r]>>
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, permitted,
                    epoch, receipt, offerUsed, stalePublish, unauthorizedUse,
                    unprovedReference>>

Release ==
    /\ lease # NoLease
    /\ lease' = NoLease
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, permitted,
                    epoch, receipt, offerUsed, stalePublish, unauthorizedUse,
                    unprovedReference>>

Collectible(g) == g \in stored /\ g[2] # head[g[1]] /\ lease # g
Reclaim(g) ==
    /\ Collectible(g) \/
        (Mutation = "ignore_lease" /\ g \in stored /\ g[2] # head[g[1]])
    /\ stored' = stored \ {g}
    /\ UNCHANGED <<head, cursor, writer, reserved, lease, permitted,
                    epoch, receipt, offerUsed, stalePublish, unauthorizedUse,
                    unprovedReference>>

Offer(r) ==
    /\ r = "a"
    /\ ~offerUsed
    /\ r \in permitted
    /\ <<r, head[r]>> \in stored
    /\ offerUsed' = TRUE
    /\ receipt' = [stage |-> "pending", root |-> r, version |-> head[r],
                    epoch |-> epoch[r], proof |-> FALSE, expired |-> FALSE]
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, lease, permitted,
                    epoch, stalePublish, unauthorizedUse, unprovedReference>>

CurrentReceipt(r) ==
    /\ receipt.stage # "empty"
    /\ receipt.root = r
    /\ receipt.epoch = epoch[r]
    /\ receipt.version = head[r]
    /\ <<r, receipt.version>> \in stored
    /\ ~receipt.expired

Ack(r) ==
    /\ CurrentReceipt(r)
    /\ r \in permitted
    /\ receipt.stage = "pending"
    /\ receipt' = [receipt EXCEPT !.stage = "accepted"]
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, lease, permitted,
                    epoch, offerUsed, stalePublish, unauthorizedUse, unprovedReference>>

Verify(r) ==
    /\ CurrentReceipt(r)
    /\ r \in permitted
    /\ receipt.stage = "accepted"
    /\ ~receipt.proof
    /\ receipt' = [receipt EXCEPT !.proof = TRUE]
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, lease, permitted,
                    epoch, offerUsed, stalePublish, unauthorizedUse, unprovedReference>>

Timeout ==
    /\ receipt.stage # "empty"
    /\ ~receipt.expired
    /\ receipt' = [receipt EXCEPT !.expired = TRUE]
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, lease, permitted,
                    epoch, offerUsed, stalePublish, unauthorizedUse, unprovedReference>>

Reset(r) ==
    /\ receipt.stage # "empty"
    /\ receipt.root = r
    /\ epoch[r] = 0
    /\ epoch' = [epoch EXCEPT ![r] = 1]
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, lease, permitted,
                    receipt, offerUsed, stalePublish, unauthorizedUse, unprovedReference>>

Revoke(r) ==
    /\ Cardinality(permitted) = 2
    /\ r \in permitted
    /\ permitted' = permitted \ {r}
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, lease, epoch,
                    receipt, offerUsed, stalePublish, unauthorizedUse, unprovedReference>>

ObsoleteReceipt ==
    /\ receipt.stage # "empty"
    /\ ~ (receipt.root \in permitted /\ CurrentReceipt(receipt.root))

CleanupReceipt ==
    /\ ObsoleteReceipt
    /\ receipt' = EmptyReceipt
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, lease, permitted,
                    epoch, offerUsed, stalePublish, unauthorizedUse, unprovedReference>>

ReceiptAdmissible(r) ==
    /\ receipt.stage = "accepted"
    /\ receipt.root = r \/ Mutation = "foreign_receipt"
    /\ receipt.epoch = epoch[r] \/ Mutation = "ignore_epoch"
    /\ receipt.version = head[r] \/ Mutation = "ignore_binding"
    /\ <<r, receipt.version>> \in stored
    /\ ~receipt.expired \/ Mutation = "ignore_expiry"
    /\ receipt.proof \/ Mutation = "ack_as_proof"

Use(r, reference) ==
    /\ (r \in permitted \/ Mutation = "ignore_revocation")
    /\ (~reference \/ ReceiptAdmissible(r))
    \* Record any unsafe event before a later cleanup can erase its evidence.
    /\ unauthorizedUse' = (unauthorizedUse \/ r \notin permitted)
    /\ unprovedReference' = (unprovedReference \/
           (reference /\ ~(CurrentReceipt(r) /\ receipt.stage = "accepted" /\ receipt.proof)))
    /\ UNCHANGED <<head, cursor, stored, writer, reserved, lease, permitted,
                    epoch, receipt, offerUsed, stalePublish>>

Next ==
    \/ \E r \in Roots:
         StartWriter(r) \/ CompetingPublish(r) \/ Acquire(r) \/ Offer(r) \/
         Ack(r) \/ Verify(r) \/ Reset(r) \/ Revoke(r) \/ Use(r, TRUE) \/ Use(r, FALSE)
    \/ \E g \in Gen: Reclaim(g)
    \/ Stage \/ LoseChange \/ Publish \/ Crash \/ Recover \/ Release \/ Timeout \/ CleanupReceipt

Spec == Init /\ [][Next]_vars
FairSpec ==
    /\ Spec
    /\ WF_vars(Recover)
    /\ WF_vars(CleanupReceipt)
    /\ \A g \in Gen: WF_vars(Reclaim(g))

ImmutableVisibility == \A r \in Roots: <<r, head[r]>> \in stored
LiveLeaseProtected == lease = NoLease \/ lease \in stored
\* A reserved, staged, or crashed writer still needs its slot even if
\* the reservation metadata is incorrectly omitted.
NoOverspend ==
    Cardinality(stored) + (IF writer.phase \in {"reserved", "staged", "crashed"} THEN 1 ELSE 0) <= Cap
CursorPinAtomic == cursor = head
FreshPublication == ~stalePublish
NoUseAfterRevocation == ~unauthorizedUse
ReferenceHasProof == ~unprovedReference

EventuallyClean ==
    /\ MustRecover ~> (writer.phase = "closed" /\ reserved = 0)
    /\ ObsoleteReceipt ~> (receipt.stage = "empty")
    /\ \A g \in Gen: Collectible(g) ~> (g \notin stored)

=============================================================================
