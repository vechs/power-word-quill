# Deploy on Kubernetes

Use **one replica**. The active GM roster, single-use tickets and WebSocket subscriptions share one process. Multiple replicas behind a load balancer can split one player’s connections. The Recreate strategy trades a short outage for predictable routing. Plan updates between games.

## Prepare the namespace

1. Check `kubectl config current-context`. Prepare an existing namespace called `quill` and a WebSocket-capable [Ingress controller](https://kubernetes.io/docs/concepts/services-networking/ingress/). The example uses the class `traefik`. Substitute your controller, hostname and certificate Secret in the same namespace.
2. Create [config.yaml](relay.md) privately. For a service in another namespace, use a reachable URL such as `http://foundry.games.svc.cluster.local:30000`. Keep the real public Foundry HTTPS origin. Use port 8080 and omit the relay TLS paths for Ingress termination.
3. Provision a TLS Secret named `quill-relay-tls` for the relay hostname with your certificate manager. Restrict Secret access with RBAC and configure [encryption at rest](https://kubernetes.io/docs/concepts/security/secrets-good-practices/). Never commit a rendered Secret.

```sh
kubectl -n quill create secret generic quill-relay-config --from-file=config.yaml=./config.yaml
```

## Deploy the relay

Download and edit this file. The Secret mounts at `/config/config.yaml`. The ClusterIP service exposes only the private listener. Restrict network access to your ingress controller, required DNS and the Foundry upstream using the policies appropriate for your cluster. For private registry access, configure an image pull Secret.

[Download relay.yaml](examples/relay.yaml)

```yaml
apiVersion: apps/v1
kind: Deployment
metadata:
  name: quill-relay
spec:
  replicas: 1
  strategy:
    type: Recreate
  selector:
    matchLabels:
      app: quill-relay
  template:
    metadata:
      labels:
        app: quill-relay
    spec:
      automountServiceAccountToken: false
      securityContext:
        runAsNonRoot: true
        runAsUser: 65532
        runAsGroup: 65532
        fsGroup: 65532
        seccompProfile:
          type: RuntimeDefault
      containers:
        - name: relay
          image: ghcr.io/vechs/call-notes-relay:latest
          imagePullPolicy: Always
          ports:
            - name: http
              containerPort: 8080
          readinessProbe:
            tcpSocket:
              port: http
            periodSeconds: 10
          securityContext:
            allowPrivilegeEscalation: false
            readOnlyRootFilesystem: true
            capabilities:
              drop: ["ALL"]
          volumeMounts:
            - name: config
              mountPath: /config
              readOnly: true
      volumes:
        - name: config
          secret:
            secretName: quill-relay-config
            defaultMode: 288  # 0440
---
apiVersion: v1
kind: Service
metadata:
  name: quill-relay
spec:
  type: ClusterIP
  selector:
    app: quill-relay
  ports:
    - port: 8080
      targetPort: http
---
apiVersion: networking.k8s.io/v1
kind: Ingress
metadata:
  name: quill-relay
spec:
  ingressClassName: traefik
  tls:
    - hosts: [relay.example.org]
      secretName: quill-relay-tls
  rules:
    - host: relay.example.org
      http:
        paths:
          - path: /v1
            pathType: Prefix
            backend:
              service:
                name: quill-relay
                port:
                  number: 8080
          - path: /v2/library
            pathType: Exact
            backend:
              service:
                name: quill-relay
                port:
                  number: 8080
```

## Check the rollout

```sh
kubectl -n quill apply --dry-run=server -f relay.yaml
kubectl -n quill apply -f relay.yaml
kubectl -n quill rollout status deployment/quill-relay
kubectl -n quill get pods,service,ingress
kubectl -n quill logs deployment/quill-relay --tail=30
```

TCP readiness checks the listener only. Preserve both `/v1` and `/v2/library`, Origin, Authorization and protocol headers. Configure your controller’s WebSocket idle timeout for long sessions. Use [a public test message](index.md#verify-the-first-connection) to check the full path.

## Rotate configuration

Apply the replacement Secret through your secret manager. The relay reads it at startup. Run `kubectl -n quill rollout restart deployment/quill-relay` followed by the status check above. Update the browser key for any changed world and verify that players reconnect.
