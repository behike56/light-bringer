WITH 'PROJECT_ID_HERE' AS projectId
MATCH path =
  (:LBNode {project_id: projectId, event_storming_kind: 'command'})
  -[:LB_REL {project_id: projectId, event_storming_relation: 'handled_by'}]->
  (:LBNode {project_id: projectId, event_storming_kind: 'aggregate'})
  -[:LB_REL {project_id: projectId, event_storming_relation: 'emits'}]->
  (:LBNode {project_id: projectId, event_storming_kind: 'domain_event'})
  -[:LB_REL {project_id: projectId, event_storming_relation: 'triggers'}]->
  (:LBNode {project_id: projectId, event_storming_kind: 'policy'})
RETURN path
